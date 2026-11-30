"""Finds GTA VI's live graphics settings (RAGE advancedGraphics) inside the
running emulator and prints or changes lodScale / grassLod.

The title keeps texLodScale_LOD..SLOD4 = 2, 4, 8, 16, 32 as consecutive
floats; lodScale and grassLod sit just before texLodScale_Global. Usage:

    python scripts\\find-settings.py                 # find and print
    python scripts\\find-settings.py --lod 0.5 --grass 0.0   # write live values

Reads (and with --lod/--grass writes) only the victory.exe process.
"""
import argparse
import ctypes
import ctypes.wintypes as wt
import struct
import sys

PROCESS_VM_READ = 0x0010
PROCESS_VM_WRITE = 0x0020
PROCESS_VM_OPERATION = 0x0008
PROCESS_QUERY_INFORMATION = 0x0400
MEM_COMMIT = 0x1000
PAGE_READWRITE = 0x04
PAGE_WRITECOPY = 0x08
PAGE_EXECUTE_READWRITE = 0x40

k32 = ctypes.WinDLL("kernel32", use_last_error=True)


class MBI(ctypes.Structure):
    _fields_ = [
        ("BaseAddress", ctypes.c_void_p),
        ("AllocationBase", ctypes.c_void_p),
        ("AllocationProtect", wt.DWORD),
        ("PartitionId", wt.WORD),
        ("RegionSize", ctypes.c_size_t),
        ("State", wt.DWORD),
        ("Protect", wt.DWORD),
        ("Type", wt.DWORD),
    ]


k32.OpenProcess.restype = wt.HANDLE
k32.VirtualQueryEx.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.POINTER(MBI), ctypes.c_size_t]
k32.VirtualQueryEx.restype = ctypes.c_size_t
k32.ReadProcessMemory.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
k32.WriteProcessMemory.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]

# texLodScale_LOD, SLOD1..SLOD4
PATTERN = struct.pack("<5f", 2.0, 4.0, 8.0, 16.0, 32.0)
NAMES = [
    "fsrSharpen?", "grassLod?", "lodScale?",
    "texLodScale_Global", "texLodScale_Mat_High", "texLodScale_Mat_Med", "texLodScale_Mat_Low",
    "texLodScale_Buildings", "texLodScale_Objects", "texLodScale_HD", "texLodScale_OrphanHD",
    "texLodScale_LOD", "texLodScale_SLOD1", "texLodScale_SLOD2", "texLodScale_SLOD3", "texLodScale_SLOD4",
    "smallCullThreshold?",
]


def victory_pid():
    import subprocess
    out = subprocess.run(["tasklist", "/FI", "IMAGENAME eq victory.exe", "/FO", "CSV", "/NH"],
                         capture_output=True, text=True).stdout
    for line in out.splitlines():
        parts = [p.strip('"') for p in line.split('","')]
        if len(parts) > 1 and parts[0].lower().startswith("victory"):
            return int(parts[1])
    return None


def regions(h):
    addr = 0
    mbi = MBI()
    while k32.VirtualQueryEx(h, ctypes.c_void_p(addr), ctypes.byref(mbi), ctypes.sizeof(mbi)):
        base = mbi.BaseAddress or 0
        size = mbi.RegionSize
        if mbi.State == MEM_COMMIT and mbi.Protect in (PAGE_READWRITE, PAGE_WRITECOPY, PAGE_EXECUTE_READWRITE):
            yield base, size
        addr = base + size
        if addr >= 0x7FFFFFFFFFFF:
            break


def read(h, addr, size):
    buf = ctypes.create_string_buffer(size)
    got = ctypes.c_size_t()
    if not k32.ReadProcessMemory(h, ctypes.c_void_p(addr), buf, size, ctypes.byref(got)):
        return None
    return buf.raw[: got.value]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--lod", type=float)
    ap.add_argument("--grass", type=float)
    ap.add_argument("--max-hits", type=int, default=20)
    a = ap.parse_args()
    pid = victory_pid()
    if not pid:
        sys.exit("victory.exe is not running")
    access = PROCESS_VM_READ | PROCESS_QUERY_INFORMATION
    if a.lod is not None or a.grass is not None:
        access |= PROCESS_VM_WRITE | PROCESS_VM_OPERATION
    h = k32.OpenProcess(access, False, pid)
    if not h:
        sys.exit(f"OpenProcess failed: {ctypes.get_last_error()}")
    hits = []
    chunk = 64 << 20
    for base, size in regions(h):
        off = 0
        while off < size:
            n = min(chunk, size - off)
            data = read(h, base + off, n + len(PATTERN))
            if data:
                i = data.find(PATTERN)
                while i != -1 and i < n:
                    hits.append(base + off + i)
                    i = data.find(PATTERN, i + 4)
            off += n
        if len(hits) >= a.max_hits:
            break
    print(f"pid {pid}: {len(hits)} match(es) of texLodScale 2,4,8,16,32")
    for hit in hits:
        # texLodScale_LOD is NAMES[11]; show 11 floats before and 1 after.
        start = hit - 11 * 4
        raw = read(h, start, 17 * 4)
        if not raw:
            continue
        vals = struct.unpack("<17f", raw)
        print(f"\n@ {start:#x}")
        for name, v in zip(NAMES, vals):
            print(f"   {name:24s} {v:g}")
        lod_addr, grass_addr = start + 2 * 4, start + 1 * 4
        for addr, value, what in ((lod_addr, a.lod, "lodScale?"), (grass_addr, a.grass, "grassLod?")):
            if value is None:
                continue
            data = struct.pack("<f", value)
            done = ctypes.c_size_t()
            ok = k32.WriteProcessMemory(h, ctypes.c_void_p(addr), data, 4, ctypes.byref(done))
            print(f"   wrote {what} = {value} at {addr:#x}: {'ok' if ok else 'failed'}")


if __name__ == "__main__":
    main()
