# CPU profile: opening cutscene at ~1 fps (2026-11-25)

Profile: `%LOCALAPPDATA%\ztrx\profile\20261125-025819-base\` (20 s WPR trace, `samply import`).
Log stats for the window (08:02:20 to 08:02:45 UTC, about 15 frames):

| log line | ms/frame | preparing | copies | textures | on the GPU | copying back |
|---|---|---|---|---|---|---|
| 08:02:26 | 1081 | 572 | 154 ms, 135 MB | 91 ms | 271 | 142 ms, 64 MB |
| 08:02:32 | 2046 | 755 | 247 ms, 155 MB | 85 ms | 277 | 110 ms, 11 MB |
| 08:02:37 | 1019 | 648 | 247 ms, 110 MB | 45 ms | 119 | 134 ms, 38 MB |
| 08:02:45 | 1376 | 882 | 351 ms, 125 MB | 65 ms | 203 | 121 ms, 51 MB |

Other log lines from the same window: the card is about 37% busy, and it sits idle 713 ms a frame
"while the submitting thread was working". There are 63 submissions a frame. One 174 MB range
(`0xd2b0000+0xae00000`) is compared 15.8 times a frame (2.87 GB a frame), and only 1.6 MB of it
is written back. The log also counts 137-151k page faults a frame.

## Caveat: two emulators were running

The trace holds **two victory.exe processes**:
- **pid 6140**: the profiled run (log `20261125-025819-base`). It used 79.2 s of CPU in 20 s.
- **pid 11040**: the earlier run (`20261125-025550-base`). It was still running and still writing its log at 08:05. It used 74.9 s of CPU and did the same work: 40 s in the shader compiler, and a submit thread with the same hot stacks.

Both share the GPU and its driver. The GPU wait times below are therefore inflated. Re-measure
with only one instance running. Everything below is about pid 6140.

## Method

1. Node loads `profile.json.gz` and keeps the threads whose `processName` is victory.exe (280 threads, 2 pids).
2. victory.exe frames are already stored as RVAs. They were symbolicated with samply's local symbol server: `samply load -n -P 3999` was started, and all 8,940 unique RVAs (and RVA-1 for return addresses) were POSTed to `/symbolicate/v5`. That read `target\diag\victory.pdb` and returned inline chains and file:line. llvm-tools has no `llvm-symbolizer` on this toolchain.
3. ntdll, kernelbase, kernel32, win32u and ntoskrnl frames were named by the nearest **export** in the local DLL's export table. Nothing was downloaded. The Nt/Zw syscall stubs are exact. **ntoskrnl names are only approximate**, because internal functions are not exported. Under memcpy, names like `MmMapIoSpaceEx` or `MmIsAddressValid` are memory-manager internals, most likely page-fault handling. Every other module is shown at module level.
4. CPU time is the sum of `threadCPUDelta`. Wall time is the sample weight (1 ms each), so off-CPU time = wall - CPU. Stacks were expanded with their inline frames. "Self, attributed" charges a sample to the deepest frame in `crates/`.
5. Scripts (scratchpad): `C:\Users\oofer\AppData\Local\Temp\claude\2c416a1a101cba00\c78899f7-14ff-49e8-9cd2-38c0ed28dc1c\scratchpad\{extract,sym,an,top,buckets,lines,fnsum}.js`. Full reports are `report_6140.txt` and `report_11040.txt` in the same folder.

## Threads (pid 6140, threads with at least 300 ms of CPU; 140 threads in all)

| thread | samples | CPU ms | % of process | what it does |
|---|---|---|---|---|
| D3D Background Thread 0-3 | 19.4-19.9k each | 40,447 (about 10.1 s each) | 51.1 | NVIDIA shader compiler `nvgpucomp64.dll` (93%) |
| 16804 (unnamed, **submit thread**) | 14,723 | 9,805 | 12.4 | `queue::execute` > `Host::execute` > `Host::submit` |
| 8344 (unnamed, title) | 11,955 | 4,405 | 5.6 | title code 48%, WaitForSingleObject, APU opus decode |
| 31328, 30832, 14884, 13328, 32496 (title recording threads) | 5.4-6.4k each | 7,652 (1.4-1.7 s each) | 9.7 | `list::*` > `draw::State::bind`, descriptor and texture upload |
| dstorage 0-19 | 1.8-2.0k each | 8,510 | 10.8 | `dstorage::read_into` (ReadFile), inflate, bcpack |
| victory-memory-map | 1,213 | 1,119 | 1.4 | `copystat::log_memory_map` (VirtualQuery walk) |
| 11028 | 6,090 | 655 | 0.8 | gameinput poll |
| 13324, 13844 | 0.9-16.8k | 641, 634 | 0.8 each | title code, ZwDelayExecution |
| victory-wide-0-4 | 1.1-1.5k each | 622 | 0.8 | blake3, detile, wait |
| victory XMA decoder | 17,365 | 385 | 0.5 | parked |
| victory-pipelines-0-7 | about 47 each | about 1 each | 0 | idle |

## Top functions (pid 6140, whole process, inclusive CPU)

| CPU ms | % | function |
|---|---|---|
| 38,982 | 49.2 | nvgpucomp64.dll (D3D background threads only; no victory caller) |
| 4,324 | 5.5 | memcpy (vcruntime140) |
| 3,485 | 4.4 | `dstorage::inflate` (dstorage.rs:850) |
| 2,024 | 2.6 | `Shadow::writing` (snapshot before submit) |
| 1,976 | 2.5 | `watch::*` (GetWriteWatch and guards) |
| 1,936 | 2.4 | `shadow::copy_wide` |
| 1,895 | 2.4 | `bcpack::decode` |
| 1,811 | 2.3 | ZwReadFile (dstorage) |
| 1,803 | 2.3 | `host::read`, that is ReadProcessMemory / NtReadVirtualMemory (1,606 of it on the submit thread) |
| 1,353 | 1.7 | `__rust_alloc`/`__rust_dealloc` (copystat `Counting` > System, VirtualAlloc/VirtualFree for big blocks) |
| 1,337 | 1.7 | ZwQueryVirtualMemory (VirtualQuery; mostly the memory-map thread) |
| 683 | 0.9 | Get/ResetWriteWatch |
| 652 | 0.8 | `Shadow::differing` |
| 415 | 0.5 | `write_mapped` (Nt/WriteProcessMemory) |
| 217 | 0.3 | blake3 (`_blake3_hash_many_avx512`) |
| 179 | 0.2 | ZwProtectVirtualMemory (VirtualProtect) |
| 63 | 0.1 | detile |

Title code (`victory-image-*.dll`) has 4.7 s of self time.

## Submit thread 16804: the critical path

Over 20.6 s of wall time the thread ran 9.8 s on the CPU. Its time by phase, grouped by the `Host::submit` line:

| wall ms | % | CPU ms | phase (file:line) | stat |
|---|---|---|---|---|
| 5,638 | 27.4 | 389 | `WaitForSingleObject(self.event)` after Signal/SetEventOnCompletion, **once per submission** (host.rs:4036) | **on the GPU** |
| 2,788 | 13.5 | 2,024 | snapshot of ranges shaders may write: `run_deferred` host.rs:5137 > `Shadow::writing` shadow.rs:1859 > `copy_wide` shadow.rs:922; plus `pooled` alloc shadow.rs:1811/827 | copying back (its "before" half) |
| 2,191 | 10.6 | 1,622 | `Batch::flush` host.rs:5324 > `Batch::update` host.rs:5238 > `Shadow::update` > `update_free` shadow.rs:2390-2392 > `copy_stale` > `copy` shadow.rs:2456 > `copy_mapped` host.rs:5375 > `read` host.rs:5466 (ReadProcessMemory), plus `watch::writes` (GetWriteWatch) | **copies** |
| 1,381 | 6.7 | 1,245 | `hand_back` host.rs:2720 > `copy_back_with` shadow.rs:1903 > `differing` shadow.rs:2060 (memcmp of 64 KiB pieces), then `read_into` and `write_mapped` | **copying back** |
| 1,163 | 5.7 | 611 | `hand_back` host.rs:2725 > `copy_back_done` shadow.rs:2140 > `give_back` shadow.rs:840 > dealloc (VirtualFree) | copying back |
| 1,003 | 4.9 | 581 | `card_back` host.rs:4110 (`card_merge` shadow.rs:2557-2570, wait host.rs:3539) | copying back |
| 1,358 | 6.6 | 229 | `list::recycle` list.rs:271 > `HostList::reset` host.rs:4432 (D3DKMT DestroyAllocation/Unlock) | preparing (lists reset) |
| 1,369 | 6.6 | 1,031 | other `run_deferred` (host.rs:5134 flush_one, 5099 copy_mapped, 5087 title_written) | copies |
| 527 | 2.6 | 155 | `Batch::flush_textures` host.rs:5280 > `shadow::wide` shadow.rs:1038 (waits on the wide workers) | **textures** |
| 540 | 2.6 | 469 | `watch::ask_once` host.rs:3932 > watch.rs:176/257 (GetWriteWatch) | copies |

The table holds the thread's largest phases.

### Self time on the submit thread, charged to the deepest workspace frame

| CPU ms | % | where | leaf |
|---|---|---|---|
| 670 | 6.8 | `copy_wide` shadow.rs:922 | memcpy |
| 558 | 5.7 | `differing` closure shadow.rs:2060 | memcmp (vcruntime) |
| 519 | 5.3 | `host::read` host.rs:5466 | kernel memmove (ReadProcessMemory) |
| 424 + 253 + 143 + 106 + 96 | 10.4 | `copy_wide` shadow.rs:922 | kernel (page faults on a freshly allocated snapshot) |
| 389 | 4.0 | `Host::submit` host.rs:4036 | ZwWaitForSingleObject |
| 217 + 124 + 75 | 4.2 | `copystat` dealloc copystat.rs:368 | kernel (VirtualFree of snapshot buffers) |
| 160 + 85 + 69 + 66 + 65 | 4.6 | `host::read` host.rs:5466 | kernel (NtReadVirtualMemory: probe, lock and map pages) |
| 113 + 93 | 2.1 | `write_mapped` host.rs:5508 | kernel memmove |
| 74 + 72 + 72 + 65 | 2.9 | `watch::ask_kernel` watch.rs:257, `uncommitted_end` watch.rs:551, `writes` watch.rs:326 | kernel (GetWriteWatch, VirtualQuery) |

### Hot stacks (submit thread, leaf first)

CPU:
- 647 ms: memcpy < `copy_wide` shadow.rs:922 < `Shadow::writing` shadow.rs:1859 < `run_deferred` host.rs:5137 < `Host::submit` host.rs:3949 < `Host::execute` host.rs:3606 < `release_held` queue.rs:384
- 558 ms: memcmp < `differing` closure shadow.rs:2060 < `differing` shadow.rs:2070 < `copy_back_with` shadow.rs:1903 < `copy_back` shadow.rs:1876 < `hand_back` host.rs:2720 < `Host::submit` host.rs:4113
- 417 + 252 + 140 + 103 + 95 ms: kernel fault paths < `copy_wide` shadow.rs:922 (same stack as the first)
- 320 ms: ZwWaitForSingleObject < `Host::submit` host.rs:4036
- 241 + 92 ms: kernel memmove < `host::read` host.rs:5466 < `copy_mapped` host.rs:5375 < `Shadow::copy` shadow.rs:2456 < `copy_stale` shadow.rs:2440/2445 < `update_free` shadow.rs:2392 < `Batch::update` host.rs:5238
- 217 + 123 + 75 ms: kernel < `copystat` dealloc < `give_back` shadow.rs:840 < `copy_back_done` shadow.rs:2140 < `hand_back` host.rs:2725
- 69 ms: kernel < `watch::uncommitted_end` watch.rs:551 < `guard` watch.rs:441 < `writes` watch.rs:342 < `update_free` shadow.rs:2390

Off-CPU (waits):
- 4,810 + 438 ms: ZwWaitForSingleObject < `Host::submit` host.rs:4036 (GPU fence event)
- 643 ms: ZwAllocateVirtualMemory < `copystat` alloc < `pooled` shadow.rs:827 < `Shadow::writing` shadow.rs:1811
- 497 ms: ZwFreeVirtualMemory < `give_back` shadow.rs:840 < `copy_back_done` shadow.rs:2140
- 295 + 197 + 209 ms: NtGdiDdDDIDestroyAllocation2, Unlock2, ZwAlertThreadByThreadIdEx < `HostList::reset` host.rs:4432 < `list::recycle` list.rs:271
- 206 ms: ZwWaitForAlertByThreadId < `shadow::wide` shadow.rs:1038 < `flush_textures` host.rs:5280
- 130 ms: ZwWaitForSingleObject < `card_back` closure host.rs:3539
- 116 ms: ZwReadVirtualMemory < `host::read` < `copy_mapped` < `Shadow::copy` (blocked inside the kernel)

## Other threads

- **D3D Background Threads (40.4 s, 51%)** have no victory caller. This is the driver compiling shaders again in the background after pipelines were made or loaded. Pipelines are not being created in this window: the `pipeline` frames total under 0.3 s, the library holds 2380 loaded and 6-7 made, and the victory-pipelines threads are idle. The source already describes this effect and offers `VICTORY_D3D12_BACKGROUND=0` (host.rs:551-569), but this run did not set it: the log has no "switched off" line. The compile is off the submit path, but it keeps 4 cores busy (8 with the second instance) and shares the driver with the submit thread. The source notes a measured 1,000-1,200 ms a frame versus 830-950 ms once these threads stopped (run 54).
- **Title recording threads (5 x about 1.5 s CPU, mostly waiting on title syncs):** the lock waits are
  - SRW/futex on `HostHeap::mirror`, `self.made.lock()` at descriptor/host.rs:1260 (about 1.1 s wall across the threads);
  - `texture::staging` `STAGING.lock()` at texture.rs:990 (0.4 s);
  - `HostHeap::keep` host.rs:1102.

  The kernel waits are D3DKMT WaitForSynchronizationObjectFromCpu in `resource::host_texture` resource.rs:1682 and `Host::upload_buffer` host.rs:5607, plus CreateAllocation in `Host::shared_buffer` host.rs:6173. Together they make up the "recording 1,429-1,994 ms (all recording threads)" in the log. These map to **textures** and to the "preparing" part that falls outside copies and textures.
- **dstorage (8.5 s):** synchronous ReadFile at dstorage.rs:931 (1.6 s CPU, 32 s wall), miniz inflate at dstorage.rs:850 (3.5 s), bcpack decode, and `xmem::write_physical` at xmem.rs:554. This is asset streaming, not a per-frame stat.
- **victory-memory-map (1.1 s):** `copystat::log_memory_map` copystat.rs:556 walks the whole address space with VirtualQuery on every 6th stat line (copystat.rs:697). The walk only serves diagnostics, but it takes the address-space lock that the submit thread's page faults and VirtualAlloc also need.
- **victory-wide (0.6 s):** blake3 (0.2 s), detile at victory-formats texture.rs:598 (60 ms), and refresh reads. Small.

## The 3 changes with the largest expected gain

### 1. Stop waiting for the card after every submission (host.rs:4036): on the GPU, about 380 ms of a frame

The submit thread calls Signal, then SetEventOnCompletion, then `WaitForSingleObject(INFINITE)` for each of its 63 submissions a frame. That wait is 27% of the thread's wall time (5.6 s over about 15 frames, about 375 ms a frame). Meanwhile the card is idle 713 ms a frame while the same thread snapshots, copies and compares. Today the CPU work and the GPU work run strictly one after the other.

Overlapping them would hide whichever is shorter: either the about 600 ms a frame of CPU work, or the about 380 ms a frame of GPU time. Two ways to get there:
- Record and snapshot submission N+1 while N runs. Wait only before `hand_back` of N, and only when N+1 touches what N's shaders write.
- At least try the existing `VICTORY_LATE_WAIT=3` with `VICTORY_RELAY=2` (host.rs:1674-1740), which docs/perf-research.md already proposes.

Expected gain: 30-40% of the frame time. Part of the wait is inflated by the second emulator on the same GPU.

### 2. Make the shader-write snapshot and compare cheap (shadow.rs:827/840, 922/1859, 2060): copying back plus snapshot, about 300 ms a frame

On the submit thread:
- the snapshot (`Shadow::writing` > `copy_wide`) costs 2.0 s of CPU;
- the compare (`differing`, 64 KiB memcmp) costs 0.65 s;
- `give_back`/`pooled` churn costs about 1.8 s wall: VirtualAlloc 0.64 s, VirtualFree 0.5 s, about 1 s of kernel page-fault time inside `copy_wide`, and about 0.4 s of dealloc kernel time.

The churn happens because the pool keeps at most 8 buffers and at most 512 MiB (`give_back`, shadow.rs:835-845). Snapshots are 100-174 MB, so the pool drops buffers and `pooled` (shadow.rs:827) allocates fresh ones, which fault on first touch: these are the 137-151k page faults a frame. The 174 MB range at `0xd2b0000` is compared 15.8 times a frame for 1.6 MB written back.

Fixes:
- Keep one persistent snapshot buffer per `Shadow`, or raise `KEPT` above the working set. Pre-fault it, or allocate it with MEM_LARGE_PAGES. This removes about 1.5 s of the 20 s.
- Let the card compare the big ranges, as the log suggests: `VICTORY_CARD_BUFFERS_MIN_MB=1` ("415 MB in copies of 1 MiB or more"). Or keep the pieces current (`keeps()`), so that only pieces the title changed are copied again.

Expected gain: about 150-300 ms a frame of "copying back" plus the snapshot part of "preparing".

### 3. Replace ReadProcessMemory in `host::read` with a plain copy (host.rs:5466; callers copy_mapped host.rs:5375 and read_into host.rs:5455): copies, about 100-140 ms a frame

`host::read` costs 1.8 s of CPU process-wide, 1.6 s CPU and 2.1 s wall of it on the submit thread. Most of that is kernel overhead in NtReadVirtualMemory: probing, locking and mapping pages (MmProbeAndLockPages, MmMapLockedPagesSpecifyCache, and a hypercall per call). The actual memmove is only part of it.

These are reads of the process's own memory. Two ways to make them plain copies:
- Copy with memcpy wherever `watch`/`texture::committed` already know the source is committed, and fall back to ReadProcessMemory only when a copy faults. A vectored handler or `__try` shim can catch the fault.
- Do the same through the mapping read lock (perf-research.md item 1).

The same applies to `write_mapped` at host.rs:5508 (0.4 s). The GetWriteWatch asks (`watch::ask_kernel` watch.rs:257 and `writes` watch.rs:326/342, 0.7 s on the submit thread) are the other kernel cost of "copies". Batching them into one ask per submission (`ask_once` is already partly that) would cut more.

Expected gain: about 50% of the "copies" kernel time.

### Also worth doing

- Benchmark with one emulator instance and `VICTORY_D3D12_BACKGROUND=0`. That frees 4 cores of compile, and the source notes about 15% per frame from it.
- Move `HostList::reset` host.rs:4432 (D3DKMT allocation destroy, 1.36 s wall) off the submit thread.
- Turn off `log_memory_map` (copystat.rs:556/697) during timing runs.

## Device method 0x218 (not a source of dropped draws)

Slot 0x218 (index 67) is a console-only `ID3D12Device` method. The PC methods end at index 43, and the newer device levels start at 0x298. The title (`game_scarlett_master.exe`) passes `(description, iid, out)`. The description is 0x60 bytes: the root signature, then four (address, size) pairs and a 64-bit hash. The pairs are a header shared by a group of pipelines, a 20-byte layout entry, 256-byte-aligned GPU code of 0x180 to 0x1f9c0 bytes, and its metadata. There is no DXIL container. This is a compute pipeline taken from the title's own `d3d12PipelineCache`, already compiled for the console GPU.

How it was mapped: by disassembling the title image at the call site, title+0x24800d5, with capstone. The calling function, title+0x2480050, looks the pipeline up in the title's cache and stores the root signature as the description's first word. It returns null when 0x218 fails. Its caller, title+0x247fd30, then makes the same pipeline with `CreateComputePipelineStateX` (0x1f0, at title+0x247fe66) from the shader container. So refusing 0x218 costs nothing. The pipeline is still made, cached and dispatched. `device.rs` now names it `native_compute`, refuses it with `out` null, and logs one INFO line.

The "dropped N without a host pipeline" count does not come from 0x218. In base5-r2, about 99% of it is listed below each fps line as "a stage of the ray-tracing structure builder, which is off". That is `VICTORY_BVH_BUILDER` being unset (pipeline.rs, `Builder`). The rest is a handful of compute pipelines the host refuses (E_INVALIDARG; this needs the debug layer to diagnose) and a few untranslated shaders.

Slot 0x1c8 is the graphics counterpart: the same kind of description with two hardware stages. It is called in a loop over a queue (title+0x24774c0) that skips an entry on failure, with no fallback in that loop. It is still unimplemented.
