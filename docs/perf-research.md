# Perf research (2026-11-25, read-only agents)

## Area
What "copies" measures. PREPARING[0] holds microseconds and PREPARING[1] holds bytes (host.rs:394-401). They are divided per frame for the line at host.rs:5710-5713. Three places add to them, all on the submitting thread unless VICTORY_WIDE_REFRESH=1:
(1) Title copies and fills run as steps at submission (HostList::run_deferred, host.rs:5078-5154).
- Step::Copy comes from the title's buffer-to-buffer CopyBufferRegion and CopyResource calls (list.rs:809-823, 871-876). CopyResource copies the whole buffer (min of both sizes).
- Step::Fill covers constants copied into list scratch memory. That includes a misaligned root CBV, which is always 64 KiB per draw (draw.rs:372-396), descriptor-table CBVs per draw (draw.rs:2008-2015) and buffer-to-texture footprints (list.rs:962-974).
- Both go through copy_mapped (host.rs:5342-5398), which is a ReadProcessMemory on our own process (host.rs:5460-5467). They are timed per step (host.rs:5079, 5152-5153).
(2) Every host-copy refresh, Batch::update -> Shadow::update (host.rs:5236-5244, shadow.rs:2348-2411). The timed span covers more than the memcpy:
- the pending-range lock and the gap splitting (shadow.rs:2358-2382);
- watch::writes, which takes the global JOURNAL mutex, collects a range of the BTreeMap into a Vec, and may call GetWriteWatch or the guard path. The guard path does VirtualQuery and VirtualProtect for re-guarding (watch.rs:303-369, 397-463, 509-541);
- the per-page loop in copy_stale (shadow.rs:2416-2448);
- one ReadProcessMe

### 1. Read write-watched title memory with a plain memcpy under the mapping read lock instead of ReadProcessMemory
Files: crates/victory-gpu/src/host.rs (copy_mapped 5342-5398, read 5460-5467); crates/victory-gpu/src/shadow.rs (Shadow::copy 2451-2461); crates/victory-gpu/src/watch.rs (title_memory_reading 602-636); crates/victory-gpu/src/texture.rs (committed/readable 834-904)
Change: Add a fast path, copy_resident(dst, src, len), used by Shadow::copy and by Step::Fill and Step::Copy:
- Take crate::watch::title_memory_reading_now() (watch.rs:630-636). If it cannot be had, fall back to today's path.
- Check the source pages with texture::readable/committed. That is QueryWorkingSetEx, 256 pages (1 MiB) per call (texture.rs:867-904).
- Then copy with std::ptr::copy_nonoverlapping.
Keep ReadProcessMemory plus read_pieces/read_sparse as the fallback when the check says a page is not there. This is the same pattern Staging::refresh_timed already uses for textures: it hashes and detiles title memory in place under the same lock after committed() (texture.rs:661-741). For Step::Copy into title memory, also check the destination (today it is checked only on failure, host.rs:5384).
Gain: Largest single gain. 170 MB at 0.23-0.6 GB/s today becomes roughly 5-10 GB/s on one thread, so the copy share of "copies" drops from about 130-730 ms to about 20-40 ms. It also removes the kernel lock traffic that contends with the title's threads and the texture threads. Measure the ceiling first with a diagnostics build and VICTORY_COPY_MODE=plain (copystat.rs:138-146, host.rs:5343-5348).
Risk: Medium. If a page is decommitted or unmapped between the check and the copy, the process crashes with an access violation; today it reads as zeros. The MAPPING lock only covers mappings the runtime announces through title_memory_remapping (watch.rs:604-614), so a VirtualFree of write-watched memory that the runtime does not route through it is not covered. Guarded view blocks are read-only, which is fine for reads. Put it behind a switch, for example VICTORY_COPY_DIRECT, and do not hold the lock across anything that maps memory (watch.rs:621-622).

### 2. Split big refreshes into about 1 MiB jobs across the wide threads, not one job per copy
Files: crates/victory-gpu/src/host.rs (Batch::flush 5291-5330, Batch::update 5236-5244, wide_refresh 5158-5173); crates/victory-gpu/src/shadow.rs (copy_stale 2416-2448, copy 2451-2461, copy_jobs 1066-1095, wide_run 1044-1046)
Change: Change the refresh into two phases.
- Phase A, serial, on the submitting thread: Shadow::update and copy_stale only decide which runs are stale. They stamp copied[page] as they do today and return a Vec of (from, to) runs instead of calling copy().
- Phase B: Batch::flush collects every run from every copy, cuts them into WIDE_JOB (1 MiB) pieces as copy_jobs does (shadow.rs:1066-1095), and runs them with wide_run. Afterwards it calls changed() and card_changed() per run on the submitting thread.
Turn it on by default only once measured. Today's VICTORY_WIDE_REFRESH splits per copy (host.rs:5314-5319), which leaves the 174 MB heap on one thread.
Gain: With ReadProcessMemory kept: 2-5 times on the copy part, if the kernel scales across threads. The gain is smaller if the cost is the working-set lock itself. Combined with proposal 1: memcpy bandwidth limited, around 10-20 ms for 170 MB. Texture refreshes got the same kind of speedup from wide_run (host.rs:5263-5289).
Risk: Low to medium. Each piece writes a disjoint part of a copy and only reads title memory. The flush still finishes before the next title-writing step (title_written, host.rs:5254-5257), so ordering is kept. The stamps are set before the bytes arrive. That is safe because nothing reads the stamps until the flush returns (all jobs are joined in wide(), shadow.rs:1036-1039). card_changed takes a mutex and merges only with the last entry (shadow.rs:2478-2482), so call it after the join, in run order.

### 3. Dedupe constant fills per list (same source and length gives one fill and one scratch range)
Files: crates/victory-gpu/src/draw.rs (root_view 378-398, table constants 2008-2015); crates/victory-gpu/src/host.rs (defer_fill 4877-4883, scratch 4942+, Step::Fill 5093-5101, Deferred.refreshed handling 4874, 5058)
Change: Add a map of (src, len) -> (gpu, dst) to HostList::Deferred, next to `refreshed`. A new defer_fill_shared(address, len) returns the cached scratch GPU address if it is present, and otherwise allocates scratch, pushes Step::Fill and inserts the entry. Clear the map wherever `refreshed` is cleared: on defer_copy (host.rs:4874) and defer (host.rs:5058). Those are the only steps that can write title memory between two fills of the same list. Use it in root_view's misaligned-CBV path (draw.rs:395-396), which copies 64 KiB per draw because a root view has no size (draw.rs:372-377), and for View::Constant in descriptor tables (draw.rs:2009-2013).
Gain: Workload dependent. With 2,894 draws a frame, 64 KiB per misaligned root CBV alone is up to about 185 MB a frame, the same order as the 174 MB measured. Cutscene draws often share per-view and per-material constants, so the bytes and the ReadProcessMemory calls drop by the reuse factor. Fills show up in the diagnostics "title copies" figure (host.rs:5094-5097). A further cut: take the CBV length from the shader's declared cbuffer size instead of 64 KiB.
Risk: Low. Scratch memory is per list and lives until reset, so sharing one range between draws of the same list is safe. The key must include len. Fills that are not constants (texture footprints, list.rs:974) should not use it, or should use it only with an exact key.

### 4. Stop re-copying partly covered 64 KiB pages: round refresh spans out to whole pages when no shader-written range is nearby
Files: crates/victory-gpu/src/shadow.rs (Shadow::update 2348-2384, copy_stale 2416-2448); crates/victory-gpu/src/host.rs (Batch::add 5206-5219)
Change: In Shadow::update, when no pending (shader-written) range overlaps the page-rounded span, widen [from, to) to [floor(from, PAGE).max(start), ceil(to, PAGE).min(end)] before update_free. Then copy_stale can stamp the edge pages (the condition at shadow.rs:2435 holds), and later flushes and submissions skip them while they stay unwritten. If a busy range is near, keep today's exact clipping.
Gain: Small to medium. Today each flush re-copies up to 2 x 64 KiB per refreshed copy at the span edges (shadow.rs:2432-2437), plus the journal and kernel round trip, whether or not the title wrote them. There are flushes at every title copy, about 70 a submission (watch.rs:148-151) and about 4,100 copies in the heap list (host.rs:5193-5196). The worst case is hundreds of MB; tens of MB a frame is typical. The misaligned 64 KiB CBV root views (draw.rs:389) are always partly covered.
Risk: Low. The extra bytes are title data copied into the copy at offsets no shader of this submission writes, because the check for pending overlap uses the widened span. It slightly increases the first copy of never-copied pages.

### 5. Check whether the big copy is NOT_WATCHED, and guard it instead of copying it whole every refresh
Files: crates/victory-gpu/src/shadow.rs (update_free 2388-2411, unwatched 1659-1661); crates/victory-gpu/src/watch.rs (writes 303-369, guard/is_view 397-507); crates/victory-gpu/src/copystat.rs (whole-copy lines 1155-1167)
Change: First, measure with a diagnostics build. Read "copied whole (memory not watched)" and its top-6 list (copystat.rs:1155-1167); a range of about 174 MB with 1 or more per frame would explain the whole figure. If ranges show up there:
- extend guard() to accept committed private memory that is not write-watched, not just MEM_MAPPED views (is_view, watch.rs:477-507). Those are the windows from the title's own allocator (shadow.rs:2841-2848);
- or have victory-hle allocate those pools with MEM_WRITE_WATCH.
That way such copies copy only the blocks that were written, instead of permanently whole (shadow.rs:2401-2410).
Gain: Potentially the whole "copies" figure if the 174 MB is a whole copy; zero if it is not. The repo has seen this before: 570 MB a frame copied whole for ranges wrongly taken as not watched (watch.rs:472-476).
Risk: Medium. Guarding hot CPU-written memory means one guard fault per written 64 KiB block per frame on the title's threads (each a few microseconds), plus VirtualProtect churn. A system call that writes into a guarded block fails (watch.rs:17-21). Run it behind a switch.

### 6. Cheap switch tests before any code: VICTORY_JOIN_COPIES=1 and VICTORY_WIDE_REFRESH=1
Files: crates/victory-gpu/src/host.rs (join_copies 2590-2611, defer_copy 4856-4875, wide_refresh 5158-5173)
Change: Run one benchmark with VICTORY_JOIN_COPIES=1. Each joined title copy removes a Step::Copy, a ReadProcessMemory call, a title_written flush (host.rs:5087) and a texture re-check (host.rs:5256). Check the "title buffer copies recorded per frame ... of them N continue the one before" line (host.rs:5756-5762) to see whether it applies. Run another with VICTORY_WIDE_REFRESH=1, which spreads refreshes when 4 or more copies are flushed together.
Gain: Small to medium, with no code change. Fewer flushes also cut repeat edge-page copies (proposal 4) and repeat texture checks. WIDE_REFRESH helps only for the many small copies, not the single 174 MB heap.
Risk: Very low. Both are existing, documented switches. A joined copy is only made when source and destination continue each other and do not overlap (host.rs:2603-2611).

### 7. Card-held copies: let the GPU copy dirty ranges from title memory opened in place, skipping the CPU staging copy
Files: crates/victory-gpu/src/shadow.rs (cards/card_limits 106-156, lookup 2787-2836, card_changed 2471-2483); crates/victory-gpu/src/host.rs (card_before 2970+); crates/victory-gpu/src/inplace.rs (place_for 137+, OpenExistingHeapFromAddress1 13-21, 231-232)
Change: For copies of 16 MB or more held on the card (the 174 MB heap): today every changed page is copied by the CPU from title memory into the CPU staging side (counted in "copies") and then uploaded to the card from the dirty list (host.rs:2970-3010). Instead, open the title range as a heap with OpenExistingHeapFromAddress1, the same machinery that place_for uses for small buffers (shadow.rs:2787-2790), and record a CopyBufferRegion per dirty run from the in-place buffer into the card buffer. Feed the write-watch runs from copy_stale straight into card dirty ranges without a CPU memcpy.
Gain: Removes the CPU copy of the heap entirely: the remaining copies time minus the journal work. The GPU moves the dirty MB over PCIe at about 10+ GB/s, so the card time added is small.
Risk: High effort and high risk:
- every page must be committed and have one protection (inplace.rs:13-21), which conflicts with guarded read-only blocks;
- the title must not unmap or remap the range while the GPU copy is in flight; today's MAPPING lock covers only CPU reads;
- opening locks the pages into memory (inplace.rs:15-16);
- the title can write the source while the card reads it, a race the CPU snapshot avoided.
Do this only after proposals 1-4.

**CRITIC on Plain memcpy of write-watched title memory under the MAPPING read lock (copy_resident) — sound=false**
I don't think the proposal is sound as written, because its core claim is false. It says that memory found committed stays committed while the read lock is held. The lock only blocks remaps that the runtime itself routes through title_memory_remapping. Only two call sites take it: XMemMapPhysicalPages (crates/victory-hle/src/modules/xmem.rs:606) and map_alias (xmem.rs:675). Every other way memory goes away skips it:
(a) XMemFreeDefault calls VirtualFree(address, 0, MEM_RELEASE) with no lock (xmem.rs:313-323). It also frees host-heap blocks through dealloc (xmem.rs:324-329).
(b) The title's own VirtualFree and VirtualProtect go straight to the host. The runtime does not intercept them, as inplace.rs:181-183 says ("once it takes that call over"). A search of victory-hle finds no NtFreeVirtualMemory or VirtualFree hook outside xmem.rs.
So one title thread can decommit or protect a pool, for example while streaming, after readable() (texture.rs:867-904) has said yes and before copy_nonoverlapping finishes. A 174 MB copy at the claimed 5-10 GB/s takes 17-35 ms, which is a long window. The resulting read fault is not recovered. The only VEH handler takes write faults alone (watch.rs:673-679: ExceptionInformation[0] != WRITE leads to CONTINUE_SEARCH). The read fault therefore goes to the crash reporter and kills the process. Today ReadProcessMemory reports the failure and read_pieces fills in zeros (host.rs:5338-5341, 5433-5450). So the change turns a rare missing-page read from "zeros" into "process crash".
The precedent the proposal relies on does not cover this. Staging::refresh_timed (texture.rs:661-741) carries the same unprotected window, but only for textures, about 39 MB a frame. Those were made safe against runtime remaps only (runs 71/74, watch.rs:592-601), not against title frees. The proposal would extend this crash exposure to all buffer copies, about 174 MB a frame across many ranges.
Secondary issues:
(1) Holding the read lock across a whole multi-MB step blocks the title thread inside XMemMapPhysicalPages for the full copy (xmem.rs:606, watch.rs:612-614). With wide_run texture readers also taking the lock, the title's mapping calls can stall for tens of ms. That changes game-thread timing. This is a stall, not corruption.
(2) readable() trusts the working-set Valid bit and never checks the protection bits (texture.rs:890-896).
(3) For Step::Copy into title memory, a memcpy write takes a different path than the kernel write. The kernel write does not fault into the handler (watch.rs:578-581). A memcpy into a block that was guarded again after watch::writing (host.rs:5371) goes through on_write (watch.rs:684-689). That works, but it changes write-detection behaviour on the submitting thread. It also lets the title decommit the destination in the same unlocked window, and a write fault on a non-writable page also ends in CONTINUE_SEARCH (watch.rs:690-694).
The gain is also smaller than claimed. The repo's own measurement puts the kernel read at about 0.6 ms/MB against 0.3 in place (texture.rs:300, 360-362). That is about 2x, not 10-40x. The ~170 QueryWorkingSetEx calls plus 1-byte probes of non-resident pages (texture.rs:895) add back part of the saving.
Revised gain: A smaller, safe version would save roughly 50-150 ms of the 279 ms in "copies", only for memory the runtime remaps itself. It is not the "largest single gain".
How to make it safe:
- Use the memcpy fast path only for source ranges that cannot disappear without the MAPPING lock: runtime-managed physical-page views, i.e. MEM_MAPPED, the kind the guards cover (watch.rs:492).
- Keep ReadProcessMemory for title private VirtualAlloc or heap memory, which XMemFreeDefault or the title can free with no lock (xmem.rs:321, inplace.rs:181-183).
- Take and release the lock per 1 MiB chunk (one readable() batch) so the title's mapping calls are not stalled for the whole copy.
- Leave Step::Copy into title memory on the kernel path.
- Put it all behind VICTORY_COPY_DIRECT.
Before building it, measure the ceiling with VICTORY_COPY_MODE=plain (host.rs:5343-5348). Also measure how much of the 174 MB lies in mapped views and how much in private memory. Without that split, the gain is unproven.

## Area
What "on the GPU" measures. It is wall-clock time on the one submitting thread, not a GPU timestamp. With the defaults (VICTORY_LATE_WAIT off, host.rs:1670-1690), every title ExecuteCommandLists becomes a synchronous host.execute call (queue.rs:514-579). It takes the submission lock, prepares, and then for each group runs ExecuteCommandLists + Signal + SetEventOnCompletion + WaitForSingleObject(INFINITE) (host.rs:4021-4041). "gpu" is prepared.elapsed() (host.rs:3981, 4072-4074), so it covers driver submit cost, queue latency, the card's real execution, and the time it takes to wake back up. In late or relay mode it is the settle wait instead (host.rs:3747-3764) or relay_wait (host.rs:2300-2318). The card_back fetch, a second ExecuteCommandLists + wait for each submission (host.rs:3521-3544), is not in this number. It runs inside the "copying back" timer (host.rs:4106-4130).

Why a 5070 Ti spends 170-580 ms there:
1. No frame overlap at all. Prepare, submit, wait and copy back run one after another on one thread under one lock (host.rs:3862, 1627-1631; run 86 in the comments: 134 + 194 + 78 ms back to back). The card sits idle during the roughly 1.2 s of preparing plus 0.66 s of copy-back, and the CPU sits idle during the wait.
2. Every title submission costs a full CPU-GPU round trip: a fence wait each (host.rs:4022-4041), plus a second one when card copies have pieces to fetch (host.rs:3533-3539). Because the GPU is mostly idle, a laptop dGPU drops to low clocks and then has

### Turn on the existing async submission path: VICTORY_LATE_WAIT=3 with VICTORY_RELAY=2
Files: crates/victory-gpu/src/host.rs:1623-1779 (late, late_free_present, relay, relay_exact), 3855-4007 (submit, late branch), 2218-2267 (late_helper), 2340-2400 (relay_worker)
Change: Benchmark with the env vars only, no code change. Submissions go to the card without a wait each (host.rs:3982-4006). The present is no longer a sync point (host.rs:1715-1731). A separate thread does copy-back while the submitting thread prepares the next one (host.rs:1743-1755). With RELAY=2, a read-dependent submission waits only for the flights that wrote what it reads (host.rs:1770-1779, 3871-3874). Then look at the LATE_STATS breakdown to see which settle reasons (WHY_SYNC, WHY_READ, WHY_STALE, WHY_MOST) still force full waits.
Gain: Largest and quickest. It removes the per-submission round trips and overlaps roughly 1.2 s of CPU preparing plus 0.66 s of copy-back with the 0.36 s of GPU work. Frame time should approach max(prep, gpu, copyback) instead of their sum, which is up to about a 40% cut by itself. It also keeps the GPU at high clocks.
Risk: Medium. The documented assumption is that the title may rewrite memory the first submission's shaders still read (host.rs:1666-1669). Title-visible fence and bottom-of-pipe values arrive later (but never early). It is off in timing runs. Each stage is a switch, so roll back by unsetting it.

### Put window copies (vertex, index, constant data) in VRAM: VICTORY_CARD_WINDOWS_MB=1024-2048
Files: crates/victory-gpu/src/shadow.rs:227-265 (window_card_most, window_card_for), 3013-3030; host.rs:6141-6153 (shared_buffer is L0 system memory)
Change: Set VICTORY_CARD_WINDOWS_MB to a budget that fits the laptop's VRAM (the 20%-free guard in card_for still applies, shadow.rs:205-215). Shaders then read windows from VRAM. Only dirty CPU-side ranges go up before each submission. Shaders write no windows, so there is no compare or fetch for them (shadow.rs:233-237). Also try lowering VICTORY_CARD_BUFFERS_MIN_MB (default 16, shadow.rs:145-156) to 4 so mid-size buffers move to VRAM too.
Gain: High on the GPU column. The data most draws read stops crossing PCIe with its latency on every load. The precedent in the comments is 50.5 to 4.5 ms for one list (shadow.rs:107-108). Expect a large share of the 170-580 ms to go.
Risk: Low to medium. It costs VRAM that textures would otherwise use (texture room rule, shadow.rs:205-210), and 'copies' preparing time may rise by the bytes uploaded each frame. Config only, so it is easy to revert.

### Measure before changing code: card clock line plus a VICTORY_GPU_TIMING diagnostics run
Files: crates/victory-gpu/src/host.rs:297-392 (CARD_CLOCK_US, card_clock_line), 4008-4066 and 4084-4091 (per-list timing, 'slow host list' and 'slow host submission'), 1219-1226
Change: Read the existing 'the card's clock per frame' log line. It reports the card's busy %, how long it was idle behind our working thread, and how long the thread stood waiting. Then run a diagnostics build once with VICTORY_GPU_TIMING=1 to get the slowest commands and pipelines on the card.
Gain: Separates real GPU execution (fixed by the VRAM placement and barrier changes) from latency and idle time (fixed by late or relay). It decides whether the windows and barrier proposals are worth doing.
Risk: None for a normal run. The timing run forces sync mode and per-list waits, so its frame rate is not representative.

### Replace blanket global UAV barriers with resource-scoped barriers
Files: crates/victory-gpu/src/list.rs:751-759 (UAV_BARRIER on any buffer barrier), 1934-1957 (barrier_groups always a global UAV barrier)
Change: For buffer barriers, emit a UAV barrier on the specific host copy's ID3D12Resource (the shadow buffer behind buffer_bytes) instead of a null-resource global one. Skip it when the title barrier is a transition between read-only states. For enhanced barrier groups, parse the groups and skip groups with no UAV or write-to-read sync. Use the diagnostics switch VICTORY_BARRIER_TEST=groups (list.rs:1940-1947) to measure the upper bound first.
Gain: Medium. Fewer full pipeline drains between the ~2900 draws and dispatches lets back-to-back passes overlap. The gain is mostly in GPU execution time.
Risk: Medium to high. Missing a real write-to-read dependency gives corruption or flicker, and it is hard to spot. Several title buffers share one host copy (windows), so a resource-scoped barrier must name the right copy.

### Fold the card-copy fetch into the same submission, dropping the second round trip
Files: crates/victory-gpu/src/host.rs:3479-3544 (card_back: second ExecuteCommandLists + Signal + WaitForSingleObject), 3977-3980 (compare list appended), 4106-4111
Change: Today the compare runs, the CPU waits, reads which pieces differ, then submits a copy list and waits again. Instead, append a GPU-driven copy after the compare in the same submission: an ExecuteIndirect or compute copy of only the flagged 64 KiB pieces into the fetched readback buffer, driven by the compare's results. Simpler variant: always copy the declared pieces when they are few. The CPU then waits once.
Gain: Medium in sync mode, smaller with relay. It removes one full CPU-GPU round trip and the clock ramp-up that comes with it from every submission that touches card copies. That time currently shows under 'copying back' (664 ms), not 'on the GPU'.
Risk: Medium. It needs a correct GPU-side compaction of the flagged pieces, plus enough readback buffer for the worst case.

### Batch title submissions until a real sync point in the synchronous path
Files: crates/victory-gpu/src/queue.rs:514-579 (execute calls host.execute for every title submission), host.rs:4021-4041
Change: If late or relay cannot be used, have queue::execute defer runs whose lists declare no shader-written ranges and no bottom-of-pipe writes. The diagnostics already count these as 'NothingBack' (host.rs:4121-4129). Append them to the next submission, sending them in one ExecuteCommandLists followed by one wait.
Gain: Medium, without late mode's semantic changes: fewer fence waits per frame for submissions whose wait 'is only for order' (host.rs:4121-4123).
Risk: Low to medium. Deferred lists must still be flushed before any title fence Signal, a present, or a read-back that could observe them.

### Keep the laptop dGPU clocked up
Files: (environment) host.rs:2872-2886 and 384-392 (card clock shows how idle the card is)
Change: While benchmarking, set the NVIDIA profile to 'Prefer maximum performance' for victory.exe. Make sure the app runs on the dGPU, not the iGPU, and that the laptop is on AC with a performance power plan. Optionally use D3D12 SetStablePowerState in a dev-mode diagnostics build only, to compare against clock-stable numbers.
Gain: Low to medium. Sync waits shrink while the GPU stays bursty (no overlap).
Risk: Low. Configuration only. SetStablePowerState needs Developer Mode and lowers peak clocks, so use it for diagnosis only.

**CRITIC on VICTORY_LATE_WAIT=3 + VICTORY_RELAY=2 (env-only async submission): fine to benchmark, but it relaxes memory ordering and the gain is overstated — sound=false**
The proposal says every point where results can be observed is settled. That holds for reads of what flights WRITE. It does not hold for the reverse hazard: writing something a flight is still READING. Each mechanism below was a sync point before and is a race now.

(1) Host copies are overwritten while earlier flights may still read them. Shadow::update skips only the `pending` ranges that shaders write (shadow.rs:2358-2382). It copies every page the title changed into the copy, and the card reads that copy directly (shadow.rs:661-666). So a flight still running on the card can see bytes the title wrote after that flight was submitted, and can see them half-written in the middle of a draw. The code documents this as an assumption, not a guarantee (host.rs:1666-1669).

(2) Textures have the same problem. Each texture has one staging buffer. The list's CopyTextureRegion "takes what the staging buffer holds by then" (texture.rs:577-591). With flights in the air, the next submission's Staging::refresh rewrites that same buffer (texture.rs:602-634, run in parallel by flush_textures at host.rs:5267-5289). An earlier flight that has not run its copy yet then uploads the newer frame's texel data. late_blocked only checks reads against `line.written` (host.rs:2070-2077), so nothing guards this.

(3) Stage 2 and up (included in stage 3) merges the title's bytes into ranges that shaders are writing at the same time. When both touch a byte, the result depends on timing (host.rs:1706-1710, shadow.rs:2234).

(4) Stage 3 removes the present as a sync point (host.rs:1715-1731, 3888-3894). The title learns about fences, bottom-of-pipe writes and frame completion only when the relay thread lands them (host.rs:1659-1662, 3353-3360). Flights can stay in the air for up to late_most = 128 lists (host.rs:1867-1878). That makes it far more likely that a title which reuses ring or dynamic buffers based on frame latency, not fences, overwrites data still in use (hazards 1 and 2). On the console that window is only a few milliseconds.

Overall it is opt-in and reversible: the README lists it under faster settings (README.md:47). But under the rule that any change which could break rendering or game logic is unsound, this one weakens the order between title writes and the card's reads in three concrete places. Any benchmark has to include image comparison, for example VICTORY_CAPTURE frames from both modes, not just ms/frame.
Revised gain: The max(prep, gpu, copyback) ceiling assumes the expensive work overlaps. It does not.

- **Preparing stays serial.** It all runs on the one submitting thread under the submission lock (host.rs:3862), and it is the largest term at 1169 ms. The relay overlaps only copy-back (664 ms) and the card's work (362 ms) with it (host.rs:1743-1755).
- **Many submissions will still wait in full:**
  - Any Step::Run returns WHY_RUN (host.rs:2079). The RELAY=2 fast path covers only WHY_READ (host.rs:3871-3877), so WHY_RUN still settles everything.
  - A cutscene's post-processing samples render targets the previous flight wrote. Each such Step::Texture hits WHY_READ (host.rs:2070-2077) and waits for that flight's copy-back to land.
  - WHY_STALE settles still happen where merge_under_writes gives up, which is after 512 changed runs (host.rs:2109-2115).
  - WHY_MOST fires when card results run low (host.rs:3971-3976).
  - A forced WHY_SYNC settle runs every 1.5 s for the sweep (host.rs:3888-3894).
- **Copy-back and refresh compete for memory bandwidth.** The relay's copy-back runs at the same time as the refresh copies (174 MB) and texture copies (39 MB) of the next submission.

Realistic estimate: about 1.25-1.55 s per frame instead of 1.88 s, a 15-30% cut. If WHY_RUN or WHY_READ fires once or more per frame, the gain may be under 10%. The 40% figure is an upper bound that needs every settle reason to be close to zero. Read LATE_STATS and LATE_WAITED (host.rs:1983-1993) before crediting any gain, and check image correctness at the same time.

## Area
Everything below comes from reading the code. I edited nothing and ran nothing.

WHAT "COPYING BACK" MEASURES. The frame line gets two counters: COPY_BACK[0] is microseconds and COPY_BACK[1] is bytes written into title memory (host.rs:291-295, read at 5714-5716, printed at 5838). In the default synchronous path the timer starts at host.rs:4106 and stops at 4130. Between those points it covers:
(a) Host::card_back for buffers whose host copy lives on the card (host.rs:4109-4111). card_back records a second command list that copies the differing pieces from the card into a CPU-visible L0 write-back buffer, submits it, and blocks on WaitForSingleObject (host.rs:3521-3544). So this second wait for the card is counted as "copying back", not as "on the GPU".
(b) hand_back over every range declared for this submission (host.rs:2662-2727).
For each copy kept on the CPU side, copy_back_with does five things (shadow.rs:1881-1966):
- compares the copy with its snapshot in 64 KiB pieces, using a memcmp on one thread unless the range is 16 MiB or more (shadow.rs:2050-2070);
- for each piece that differs, finds the first and last differing byte;
- reads that span of title memory through ReadProcessMemory (host.rs:5454-5467), merges it byte by byte (shadow.rs:1943-1950), and writes it back through NtWriteVirtualMemory (host.rs:5496-5509);
- before the write, opens the write guards over the span (watch::writing, which calls VirtualProtect once per guarded block; watch.rs:561-587);
- counts n

### Turn on the existing switches for the next benchmark: VICTORY_WIDE_BACK=1, VICTORY_WIDE_MERGE=1, then add VICTORY_LATE_WAIT=1 VICTORY_RELAY=1
Files: none (environment only); behaviour in crates/victory-gpu/src/shadow.rs:938-962, host.rs:1514-1525, host.rs:1623-1660, host.rs:1765-1768
Change: First try WIDE_BACK=1 with WIDE_MERGE=1. These spread the snapshots, the CPU compare and the merge of card pieces over the worker pool. Then try LATE_WAIT=1 with RELAY=1, which moves the whole copy-back off the submitting thread so it overlaps the next submission's preparing (relay_land, host.rs:3361). Compare the per-frame 'copying back' figure, the relay line (host.rs:2496-2509) and the card-fetch line (host.rs:5817-5833).
Gain: WIDE_BACK: the 35-50 ms a frame of single-threaded compare and snapshot measured in run 86 (shadow.rs:942-947), divided by 4-6 threads. WIDE_MERGE: the card-copy merge, about 630 pieces and 40 MB a frame in run 104 (host.rs:1517-1521), across 8 jobs. RELAY: most of the copy-back time moves off the critical path. The title still waits for it at settle points.
Risk: Low for WIDE_BACK and WIDE_MERGE: they are off by default but documented as equivalent. Medium for RELAY: it is a newer, more complex path (flights, card_merge_relay, which leaves some bytes alone).

### With LATE_WAIT: one card fetch per settle instead of one per flight
Files: crates/victory-gpu/src/host.rs (Host::settle around 3787-3811; Host::card_back 3479-3601)
Change: Today, inside the copy-back timer, settle calls self.card_back(card, submitted, &mut seen) once per flight (host.rs:3794-3796). Each call that finds pieces records its own copy list, submits it, signals and waits (3525-3544). Instead: gather every flight's pieces first, keeping the shared `seen` dedup (3788) and the per-flight plans' `differs` offsets (each plan's `at` is distinct: work.taken advances at 3102-3131). Record them into one fetch list and wait once. Then run the card_merge calls in the same order as today.
Gain: Saves (flights per settle - 1) waits for the card at each settle. Those waits sit inside 'copying back' (CARD_STATS[6], host.rs:3553). With several flights per settle this could be tens of ms a frame.
Risk: Low to medium. The fetched buffer must be sized for the sum (host.rs:3514-3517 already grows it). The plans' differs ranges must stay valid until all are read; card_done runs after the loop (3823-3825), so they do.

### Fetch the card's differing pieces in the same submission (no second round trip)
Files: crates/victory-gpu/src/host.rs (card_before 2970-3180, the compare list 3132-3177; card_back 3479-3601) plus the compare shader
Change: Today the compare after the lists only flags differing 64 KiB pieces (host.rs:3157-3167), and card_back then submits a separate copy and waits again (3521-3544). Instead, extend the compare, or add a second dispatch in the same check list, to copy each flagged piece into a compacted CPU-visible (L0 write-back) fetch buffer and record its offset. The copy is a compute copy, since D3D12 has no indirect CopyBufferRegion; offsets come from an atomic counter or a prefix over the flags. The fetch buffer comes from shared_buffer (host.rs:6145-6190). card_back then reads the results right after the main wait. If the buffer overflows, fall back to the current path.
Gain: Removes one full wait for the card, plus its scheduling latency, from every submission that uses card copies. In the synchronous path that is up to one extra wait per submission (about 31 submissions a frame in run 28, draw.rs:75-76).
Risk: Medium. New shader work and a new buffer. Writing about 40 MB a frame to system memory over PCIe from a shader adds GPU time, though the separate copy already moves the same bytes over the same bus. Needs the existing UAV barrier, which the check list already has (host.rs:3145-3153).

### Parallelize the CPU-side merge and kernel writes in hand_back
Files: crates/victory-gpu/src/host.rs:2662-2727 (hand_back), crates/victory-gpu/src/shadow.rs:1881-1966 (copy_back_with)
Change: Even with WIDE_BACK, the merges run one after another (host.rs:2687-2692, 2719-2724). Each one makes a ReadProcessMemory and an NtWriteVirtualMemory call per differing piece (shadow.rs:1934, 1953) and opens guards (watch.rs:561-587). Split the spans into groups whose title address ranges do not overlap, across all Shadows, since copies of different kinds can cover the same title bytes (shadow.rs:1745-1747). Run each group as a job on crate::shadow::wide_run (shadow.rs:1044-1046), each with its own `title` scratch buffer. Then call copy_back_done for all, in order, as now (2693-2695).
Gain: The per-piece kernel reads and writes plus the merge loop, which is most of hand_back once the compare is parallel, divided by 4-6 threads. Run 104's numbers put the merge and its kernel calls at 40+ ms a frame for the card side alone (host.rs:1517-1521).
Risk: Medium. watch::writing serializes on the guards lock (watch.rs:584), so the gain depends on how many pieces touch guarded blocks. Overlapping title ranges between two Shadows must stay on one thread.

### Lazy copy-back: hand GPU writes to title memory only when something on the CPU side can observe them
Files: crates/victory-gpu/src/shadow.rs (writing, copy_back_with, copy_back_done, update/update_free 2348-2411), crates/victory-gpu/src/watch.rs (guards 561-587, fault path), crates/victory-gpu/src/host.rs (hand_back 2662, late_blocked/stale_under_flights callers 3868-3947)
Change: Skip what the title never reads. The host copy already holds the merged GPU bytes, and GPU consumers read the host copy, not title memory. So instead of writing every differing piece into title memory after each submission, keep a per-Shadow list of pending pieces: offset ranges whose host copy is newer than title memory. Mark those title blocks no-access through the existing guard machinery. Merge a pending piece into title memory only when one of these happens:
(a) a guard fault: the title's CPU reads or writes it;
(b) a kernel write announced by watch::writing / kernel_will_write;
(c) another of our copies or a texture refresh is about to read those title bytes;
(d) a refresh of this same Shadow covers it. That refresh must not overwrite the newer host-copy bytes: merge first, then mark the page current.
As a first step, do this only for big buffer copies in a frame with no CPU access.
Gain: Potentially most of the 140-540 ms, plus part of the 'copies' re-refresh (shadow.rs:1957-1961), for data the title only produces and consumes on the GPU (the usual case for a world heap). Pieces the CPU does touch pay the same cost, but later and in fewer pieces.
Risk: High. Read-protecting title memory means faults on every title touch of pending blocks. The fault handler must merge with the same exact-byte rule. The runtime's remapping (watch.rs:589-602) and the kernel-write paths must all go through it. Another Shadow over the same title bytes is not told today (shadow.rs:1745-1747) and would have to be. Do it only behind a new switch and validate against the eager path.

### Stop our own copy-back writes from being re-refreshed as title writes
Files: crates/victory-gpu/src/shadow.rs:1951-1961 (copy_back_with), 2416-2440 (copy_stale), 2334-2339 (how merge_under_writes notes a page current)
Change: After write_mapped of a merged span, the host copy and title memory hold identical bytes for that span ('*h = merged', shadow.rs:1949). For each whole page fully inside the merged span, set copied[page] to a watch timestamp taken before the read_into. merge_under_writes already does this at shadow.rs:2334-2339. The next refresh then skips those pages, unless the title wrote them after that timestamp.
Gain: Part of the 'copies 174 MB / 279 ms' figure: the pages the comment at shadow.rs:1957-1961 says are copied once more each frame (some dozens of MB).
Risk: Medium. Needs a cheap 'now' from the watch. Asking the whole range was measured as too slow (shadow.rs:1958-1961), so a timestamp source that does not ask per range is needed. Partial pages must stay stale.

**CRITIC on Env-only benchmark: WIDE_BACK + WIDE_MERGE, then LATE_WAIT=1 + RELAY=1. WIDE_BACK holds up. WIDE_MERGE has an unguarded title-memory race. The relay combo makes WIDE_MERGE and half of WIDE_BACK do nothing. — sound=false**
WIDE_BACK holds up. Snapshots are noted in Shadow::writing (shadow.rs:1843-1852) only for the parts that no pending range already holds (shadow.rs:1788-1806). They are taken in exactly one place, after every run_deferred and batch.flush and before ExecuteCommandLists (host.rs:3948-3967, 3986), and writing() has only one caller (host.rs:5137). Nothing in that window writes a non-carded copy inside a declared range. Refreshes skip pending ranges (shadow.rs:2358-2381). Step::Copy and Step::Run (list.rs:1298-1305) write title memory. Step::Host writes scratch memory or flags (draw.rs:2195-2209, texture.rs:585-588, host.rs:5000-5008). merge_under_writes runs before run_deferred (host.rs:3937-3946). The snapshot buffer cannot be given back meanwhile because pending is non-empty (shadow.rs:2117). Under the relay, take_snapshots copies without the `before` lock (shadow.rs:1076-1079), but only into this submission's new parts, which by construction (shadow.rs:1788-1805) are disjoint from what relay_merge touches for earlier flights.

WIDE_MERGE (host.rs:1514-1525, 3555-3583) is the problem. The proof of independence rests on "a piece is its own bytes of its copy and of title memory" (host.rs:1520-1521, 3556-3557). That is true per copy, because spans are joined per shadow (host.rs:3103-3112) and cut on the 64 KiB grid (shadow.rs:385-388). It is not true for title memory. BUFFERS is keyed by (start address, resource) (shadow.rs:2655-2659, 2764-2776), so two title buffers placed over the same heap memory get two separate copies. Every copy of 16 MB or more goes to the card (shadow.rs:193-198, 2787, 2796). card_merge reads title memory, merges its own GPU bytes in, and writes the whole first..last stretch back (shadow.rs:2557-2570). Its SAFETY note still says "only the submitting thread writes it" (shadow.rs:2545-2546). Two such aliased copies can both have differing pieces in one plan and land in different chunks. Then two workers read the same title bytes, and the later write puts the title's old bytes over the other copy's shader writes, so a GPU result is lost. That failure is silent and nothing guards against it. Run one after another, the second merge would read the first one's result.

RELAY: no new break found. Title memory is complete before any signal (host.rs:3383-3431). The documented assumption still holds: rewrites between submissions may be seen by earlier shaders (host.rs:1666-1669). Two problems with the plan itself:
(a) With RELAY on, card copies merge through relay_card_back, one piece after another (host.rs:3340-3347). wide_merge() is read only inside card_back (host.rs:3555), so WIDE_MERGE does nothing in step 2. The CPU compare is already spread over threads by relay_hand_back's find_all whatever WIDE_BACK says (host.rs:2429).
(b) Setting VICTORY_LATE_WAIT=1 overrides the relay's own stage 3 (host.rs:1681-1686). That puts settles back at the present (host.rs:1715-1731) and at stale ranges with no merge_under_writes (host.rs:2109-2117). The README's tested settings are VICTORY_RELAY=2, or VICTORY_LATE_WAIT=3 with VICTORY_WIDE_BACK=1 (README.md:47).
Revised gain: WIDE_BACK on its own is safe to benchmark. Expect roughly the 51 ms of snapshots plus 35 ms of compares measured in run 86 (shadow.rs:942-947), divided by the worker count, so about 60-70 ms a frame at best. That only applies to non-carded copies (hand_back skips carded ones, host.rs:2668). Do not include WIDE_MERGE until card_back keeps title RMWs from overlapping, for example by grouping pieces by title address range, or serialising copies whose title ranges overlap. Its ceiling is the per-piece CPU merge of about 40 MB a frame. The fetch wait it never touches (host.rs:3521-3541) is likely most of the 664 ms. For step 2, use VICTORY_RELAY=2, or VICTORY_RELAY=1 without VICTORY_LATE_WAIT, so it runs at stage 3. Add WIDE_BACK only for the snapshots. Then the copy-back (relay_land, host.rs:3361) and the present overlap the next preparing. That could hide a large part of the 664 ms copy-back and some of the 362 ms GPU wait. The 1169 ms of preparing (textures and copies) is untouched, so the frame stays at about 1.2 s or more.

## Area
Findings (read-only; I only used Grep and Read).

HOW PIPELINES ARE MADE
- Host pipelines are built lazily. Each title pipeline object gets its own `Pending` (pipeline.rs:505). That is the case even when another object has the same key, because nothing interns them. A pipeline is queued at creation if an earlier run used it (make.rs:142-147, pipeline.rs:507), and again on its first draw (make.rs:120-131).
- Work runs on a pool of worker threads: half the logical processors, clamped to 2..8 (make.rs:300), all at THREAD_PRIORITY_BELOW_NORMAL (make.rs:309). There is one global queue. Requested pipelines are served first-in first-out, then early ones (make.rs:250-258). No worker is kept free for requested work, so a requested pipeline waits until a worker finishes its current early job, and one compile can take seconds (make.rs:3-4).
- Each job runs in sequence on its worker:
  1. Translate each stage once per process. This uses a OnceLock (pipeline.rs:135-172) and goes through the disk cache (shader_cache.rs:94-154).
  2. Build a root signature for every Pending (host.rs:491).
  3. Try the D3D12 pipeline library; if that misses, call `CreateGraphicsPipelineState` and store the result (library.rs:509-562).
  4. If the driver refuses the rectangle geometry stage, compile a second time without it (host.rs:654-662).
- DXC and dxil.dll are not used at runtime. The DXIL is emitted directly and given an in-house MD5 hash (emit/container.rs:330-337). The validator is only used by tests 

### Give requested pipelines dedicated workers, more workers, and normal priority while requests wait
Files: crates/victory-gpu/src/pipeline/make.rs:250-258, 266-328
Change: Raise the worker count from (n/2).clamp(2,8) at make.rs:300 to something like (n-2).clamp(4,16), behind a VICTORY_PIPELINE_WORKERS override. Keep 2 or more workers that only serve `requested` and never pick up early jobs; one way is a second pop() variant that returns only from `requested`. Run workers at THREAD_PRIORITY_NORMAL, or switch to normal while `requested` is non-empty, instead of the fixed BELOW_NORMAL at make.rs:309.
Gain: Large. Requested pipelines no longer wait behind early compiles that can take seconds. CPU time for driver and translation work can as much as double on a 16-24-thread laptop CPU. This should shorten the number of frames that flash, likely from tens of frames to a few.
Risk: Low to medium. More threads at normal priority compete with the title's recording threads and wide_run texture work (shadow.rs:981), so preparing time per frame may rise slightly while the queue drains. The driver's compile memory grows with the number of concurrent compiles.

### Key shader translations by the translator, not by the whole executable
Files: crates/victory-gpu/src/shader_cache.rs:43-90
Change: Replace BLAKE3(current_exe) with a fingerprint of what can change a translation. For example, a build.rs could embed the BLAKE3 of the victory-shader crate sources (and any crate the emitter depends on) together with the switches already hashed at lines 47-77. Keep the exe hash as an opt-in strict mode (VICTORY_SHADER_CACHE_STRICT=1).
Gain: Large on every run after a rebuild that leaves the translator untouched. Today every such run translates every shader again, at up to about 0.4 s per program (make.rs:3-4), before the library lookup can even run, because the library name depends on the DXIL (host.rs:514, 641). With this change, warm runs go straight to library loads.
Risk: Medium. If the fingerprint misses an input that affects translation (a dependency crate, a cfg or feature, the probe_view_limit result at pipeline.rs:179), a run gets stale DXIL. That could be wrong rendering or a device removal. The hashed inputs must cover everything the emitter depends on.

### Stop library saves from blocking workers and rewriting the whole library every 20 s
Files: crates/victory-gpu/src/pipeline/library.rs:554, 566-639; crates/victory-gpu/src/pipeline/make.rs:313-317
Change: Do not call save(false) from the workers after every make (make.rs:316). Save once when the queue drains (make.rs:335-346) and at exit (lifecycle.rs:291). Alternatively, raise SAVE_EVERY to several minutes while WAITING > 0. Run the save on its own low-priority thread so no worker serialises a library of over 1 GB.
Gain: Medium. Each save serialises the whole library (library.rs:584-607; 1,352 MB in run 60) while holding `saving.write()` (library.rs:589), so every finishing worker blocks at its store (library.rs:554), and one worker stops compiling. During the cutscene backlog that happens every 20 s, which is roughly every 10 frames at 0.5 fps.
Risk: Low. A crash before the drain or exit save loses the pipelines made since the last save. They are only recompiled on the next run, with no wrong result.

### Intern Pending by key so identical title pipelines share one host pipeline
Files: crates/victory-gpu/src/pipeline.rs:497-507; crates/victory-gpu/src/pipeline/make.rs:44-60
Change: In hand_out, look up a global HashMap<key, Weak<Pending>> before creating an Arc<Pending>, and reuse the live Pending when there is one. The key would be the blake3 of stage + full shader hash + describe(); widen it from 16 hex to the full hash for safety. Add a counter of hits so the effect can be measured.
Gain: Unknown until measured, potentially large. The title creates about 60,000 pipelines in 20 s and draws with only a few (pipeline.rs:6-8). Every duplicate object currently gets its own root signature (host.rs:491), its own library load, and, when two are made at once before either is stored, its own driver compile (library.rs:529-544 stores only after the compile). It also shrinks the early queue and the misleading 'being made' count.
Risk: Low to medium. The key must cover every field that goes into the host description; describe() already serves as the library and early key (host.rs:183-209). Releasing a pipeline object must only drop a reference, which Arc and Weak already give.

### Stop the flashing: repeat the last image when draws were dropped for 'being made'
Files: crates/victory-gpu/src/pipeline/make.rs:120-131; crates/victory-gpu/src/draw.rs:276, 356, 1673-1694; host.rs present path
Change: Count per frame the draws dropped because ready() returned None while made is unset (not untranslated or refused, cf. make.rs:74-92). Behind VICTORY_HOLD_INCOMPLETE=1, when that count is above zero, present the previous back buffer instead of the incomplete frame. Optionally also lift the wait budget to a few seconds while frame::current() is below some N, or during loading.
Gain: Removes the blue and black flashing entirely, because the viewer sees only complete frames. It does not make the queue drain faster.
Risk: Low with the switch off by default. With it on, the image freezes until the cutscene's pipelines are made, and audio keeps running. A pipeline that never finishes would freeze the picture forever, so cap the hold at a few seconds.

### Prune and order the early list by when the last run first used each pipeline
Files: crates/victory-gpu/src/pipeline/library.rs:433-435, 564-639, 678-708; crates/victory-gpu/src/pipeline/make.rs:140-147, 221-258
Change: Write this run's used keys with the frame of first use, instead of the union of every earlier run's keys capped at 8,192 (library.rs:705, which never prunes and stops adding once full). Make early jobs in first-use order (a priority queue instead of the VecDeque in make.rs:221-224). Drop keys unused for several runs. Report requested and early waiting counts separately on the frame line (make.rs:111-116).
Gain: Medium. The opening cutscene's pipelines are made first during loading. Once the set is full, pipelines first seen today never get added, and this fixes that. The '900 being made' figure would also show the real backlog.
Risk: Low. Only the file format and its ordering change; an old file can be read as unordered.

### Skip work done on every translation call, even on cache hits
Files: crates/victory-gpu/src/pipeline.rs:176-197; crates/victory-gpu/src/pipeline/host.rs:588-596, 654-662
Change: (a) Store `used` and `stores` in the shader cache entry, or cache them per container, so that a hit no longer runs native_programs and the gfx10 decode. (b) Remember per (vs, ps) when the rectangle geometry stage was refused, and on later builds go straight to the plain pipeline. That avoids a second driver compile.
Gain: Small: milliseconds per shader for (a), and one full extra driver compile per refused rectangle pipeline for (b).
Risk: Low for (b). For (a), the cache entry's encoding must add the new fields (shader_cache.rs:8-10 warns about this), and the build key must change so old entries are not misread.

**CRITIC on More, dedicated, normal-priority pipeline workers: sound only with a wakeup fix; modest gain, no fps change — sound=true**
The change does not alter what gets made or what the title reads. It only changes scheduling, and the safety argument holds. Pending::make goes through OnceLock::get_or_init (make.rs:62-64). Claims happen under the QUEUE lock: pop sets MAKING at make.rs:256, and push skips entries whose state is already that high or higher (make.rs:237-240). The library side already allows concurrent calls. Loads of the same name are serialized by same_name (library.rs:414-418), compiles run outside any lock (library.rs:540-544), and stores take the saving read lock (library.rs:554). Shared shaders translate once through their own OnceLock (host.rs:363, 375). Drawing still waits for `made` (make.rs:126-130, 189), so no new race on title memory.

There is one implementation trap, which is a liveness bug rather than a rendering bug. All workers sleep on one Condvar AVAILABLE (make.rs:262, 291), and start() wakes it with notify_one (make.rs:281). If some workers only serve `requested`, an early push can wake one of them. That worker finds nothing it may take and sleeps again, so the wakeup is lost and the early job waits for an unrelated later notify. The fix is a second Condvar for requested-only workers, or notify_all, or having a requested-only worker re-notify when it declines. Also keep the `requested` check before the early scan in both pop variants (make.rs:251).

Normal priority puts the workers on equal footing with the title's recording and loading threads. That conflicts with the comment at make.rs:305 and with the reason for this design: the title's GPU watchdog ended a run when pipeline work slowed its frames (make.rs:5-8). With up to 16 normal-priority workers plus wide_run (2-6 threads, shadow.rs:981) and dstorage (n threads, victory-hle dstorage.rs:423), preparing time can rise, and on a laptop clocks may also drop under the extra load. Prefer switching to normal only while `requested` is non-empty and only on the dedicated workers. Keep the general pool BELOW_NORMAL and use a smaller cap, such as (n-4).clamp(2,12).
Revised gain: Small to moderate, and only during pipeline bursts. Steady-state fps does not change. Requested pipelines already jump ahead of early ones (make.rs:251), so a requested job waits only when every worker is mid-compile on an early job. The dedicated workers remove that wait. Extra workers raise throughput for driver compiles and translation, so the "900 being made" backlog drains faster and more ready() waits finish inside the 500 ms budget (make.rs:98-107, 189-195). That should cut the 760 dropped draws per frame and shorten the flashing. The 1878 ms frame is dominated by copies, texture refreshes and copy-back (1169 + 664 ms), which this change does not touch, so fps stays near 0.5. Preparing time may even rise slightly while the queue drains.

## Area
I only read files for this. Nothing was edited, built or run.

How a frame runs by default (VICTORY_LATE_WAIT and VICTORY_RELAY unset): the title's ExecuteCommandLists call runs the whole host submission on the title's own thread. queue.rs:516-579 calls host.execute (queue.rs:574), which calls submit(runs, false) (host.rs:3605-3607). submit takes the one submission lock (host.rs:3860-3862), prepares (run_deferred and batch.flush, host.rs:3948-3956), sends the lists, and then waits with WaitForSingleObject(INFINITE) for each group (host.rs:4022-4041). Copy-back runs after that (card_back and hand_back, host.rs:4106-4130), then read-backs and bottom-of-pipe writes (host.rs:4131-4138). The split and cut paths call host.execute the same way (queue.rs:163-168, 238-243, 378-389).

So the title CPU, our preparation, the card and the copy-back run strictly one after another. The card sits idle during the 1169 ms of preparing and the 664 ms of copy-back. The title is blocked through all of it. There is also no overlap between frames, because a present is a synchronous execute (host.rs:6012) unless stage 3 is on (host.rs:1729-1731, 5964-6011).

The same lock also serializes every queue (graphics and compute) from preparation through copy-back (host.rs:3860-3861).

Sleeps and timers that could cap fps:
1. frame.rs wait (frame.rs:120-152) sleeps at most one tick (16.7 ms). A late frame ends at once on the tick that passed (frame.rs:137-144), unless VICTORY_LATE_WAITS=1 is set. Note the t

### 1. Measure, then cut, the pipeline wait budget (VICTORY_PIPELINE_WAIT_MS=0..50 during the cutscene)
Files: crates/victory-gpu/src/pipeline/make.rs:97-108, 120-131, 162-214; pipeline.rs:390-395; draw.rs:760,1686,1726,2094,2165,2289
Change: First run with diagnostics and read PipelineWaitUs (make.rs:209-213) to confirm the time spent. Then set VICTORY_PIPELINE_WAIT_MS=0 or 30-50. The structural version: stop waiting on the recording thread at all, and drop or defer the draw while the pipeline is built asynchronously. Also give REQUESTED pipelines priority over EARLY ones in the queue (make.rs:221-238), so the 900 pending get built in the order the title asks for them. Optionally, add the wait time to the fps line next to 'being made' so it is no longer invisible.
Gain: Up to 500 ms per frame (about 25% of 1878 ms) while pipelines are being made, and the title gets to its submission sooner. It is free once the cache is warm. At 0.5 fps this is the only fixed timer that can stall the title for hundreds of ms.
Risk: Low for correctness, but more draws are dropped or go missing in the first frames after a new shader appears, until the workers catch up. This is visible as flicker or missing geometry and has no effect on memory state.

### 2. Turn on the existing pipeline: VICTORY_RELAY=2 (sets VICTORY_LATE_WAIT to stage 3)
Files: crates/victory-gpu/src/host.rs:1670-1779 (late, late_stage, late_free_present, relay, relay_exact), 2218-2401 (late_helper, relay_worker), 3615-3662 (execute_late), 3711-3723 (settle with relay), 3855-4007 (submit late path); queue.rs:157-162, 372-377, 767-776; shadow.rs:457-473
Change: Run with VICTORY_RELAY=2. Then each title submission is prepared and sent without a wait (host.rs:3982-4006). The victory-relay thread lands flights as the card finishes them and does the copy-back off the submission lock (host.rs:2340-2401, 1743-1755). The present goes out as its own flight and does not settle (host.rs:1715-1731, 5964-6011, queue.rs:772-776). Read the late_line breakdown (host.rs:2447-2478) and fix the largest settle reason. WHY_READ means a title buffer copy, a fill or a texture over flight-written memory (blocked_by, host.rs:2047-2085). WHY_RUN means a Step::Run, which always settles (host.rs:2079). WHY_STALE comes from host.rs:3937-3946. WHY_MOST means 128 lists in the air (host.rs:1874-1879). Relay=2 already narrows WHY_READ and WHY_MOST to partial waits (host.rs:3871-3874, 3652-3654). A structural follow-up: make Step::Run declare the ranges it reads and writes, so it can go through blocked_by instead of settling unconditionally.
Gain: Ideally the frame drops from prep + GPU + copy-back in sequence to about max(prep, GPU + copy-back on the relay thread). With the current numbers that is roughly 1878 down to 1170-1300 ms (1.4-1.6x), more if settles are rare. The 362 ms of GPU and most of the 664 ms of copy-back come off the critical path.
Risk: Medium. The mode is off by default and its own docs list new assumptions: the title may rewrite memory before the card reads it (host.rs:1666-1669), and a byte written by both title and shader goes to the title if the shader wrote it first (host.rs:1706-1710). Bottom-of-pipe writes and fences reach the title later (host.rs:1659-1661). Also, a blocking fence wait with a null event settles, and returns E_NOTIMPL if the value is still not reached (fence.rs:90-103). It is disabled with kept snapshots and in the timing run.

### 3. Spread the copy-back over threads (VICTORY_WIDE_BACK=1), and VICTORY_WIDE_REFRESH=1 for copies
Files: crates/victory-gpu/src/shadow.rs:940-961; host.rs:4112-4113 (hand_back), 2662 (hand_back), 5158-5173 (wide_refresh), 5308-5326 (Batch::flush)
Change: Turn on VICTORY_WIDE_BACK=1, which lets hand_back compare and merge declared ranges across ranges in parallel. Turn on VICTORY_WIDE_REFRESH=1, which spreads the roughly 60 per-copy refreshes of each flush over the wide_run threads, the way textures already are (host.rs:5271-5283). Each works on its own or together with proposal 2.
Gain: Copy-back runs at 70 MB in 664 ms, about 105 MB/s, which is clearly bound by the compare and merge, not by memory bandwidth. Several threads could cut it by 50-75% (around 300-500 ms per frame in default mode). Copies are 279 ms; spreading them could save around 150-200 ms. In default mode this time is serial on the title thread, so the savings go straight into frame time.
Risk: Low to medium. Both switches exist but are off by default, so they have had less testing. Any contention on the write-watch journal or guard locks (host.rs:5167-5169) reduces the gain.

### 4. A real submission thread: return the title's ExecuteCommandLists at once and hold the title only at observation points
Files: crates/victory-gpu/src/queue.rs:516-579, 130-204, 309-424, 757-841; host.rs:3605-3662, 3855-3907; list.rs detach/recycle
Change: Even with proposal 2, preparation (1169 ms, run_deferred and Batch::flush, host.rs:3948-3956) still runs on the title thread that called the queue, under the submission lock (host.rs:3862). The structural step: in execute (queue.rs:548-579), detach the lists as hold() already does (crate::list::detach) and push them to a per-device submit thread. That thread runs submit/execute_late in queue order. The title thread returns at once and records frame N+1 while frame N is prepared and its GPU work runs. The title blocks only where it can observe results: fence SetEventOnCompletion and GetCompletedValue (fence.rs:78-111), Signal (queue.rs:613-630, which must go behind the work the thread has queued, like late_signal), value waits (queue.rs:426-432), page mapping (queue.rs:903-948, 'every earlier submission has run'), and present. The present should allow at most 1-2 frames queued, using a frame-count semaphore in place of the settle at queue.rs:768-771. Preparation copies title memory at prepare time, so the thread must reach a submission's prepare before the title can overwrite its sources. Do this by keeping prepare synchronous for submissions whose steps include Copy, Fill or Run, or by having the title wait on the thread at its next Map, Unmap or fence call.
Gain: The largest gain: title recording, host preparation, GPU and copy-back become a 3-4 stage pipeline. The frame tends toward its slowest stage, about the 1169 ms of preparing today, and much less after proposal 3, instead of the sum of all stages. That is roughly 1.6-2x on top of proposal 2. Most of the title's own CPU time (recording, pipeline waits) disappears from the critical path.
Risk: High. Today's code assumes that 'our submissions run when they are made' (queue.rs:600-601, 631-637; fence.rs:1-2). The title reading title memory that preparation has not copied yet, or writing memory that a pending prepare will copy, becomes a real race. Every queue-wait, fence and page-mapping path has to be made order-aware. Device-removal reporting gets harder.

### 5. Narrow the submission lock: stop holding it across prepare, card wait and copy-back for unrelated queues
Files: crates/victory-gpu/src/host.rs:3860-3862, 4022-4041, 4106-4138
Change: The lock is held from preparation through copy-back because 'snapshots and the ranges shaders write are per host copy, not per submission' (host.rs:3860-3861). In default mode, release the lock during WaitForSingleObject (host.rs:4036) when the submission declares no shader writes and no card plan. These are the 'NothingBack' submissions already counted in diagnostics (host.rs:4124-4129). Then the compute and graphics queues' preparation can overlap the other's GPU wait. A finer version uses per-shadow locks for the write-range bookkeeping, in place of the global one.
Gain: Moderate, depending on what share of submissions write nothing back (diagnostics C::NothingBack and NothingBackUs show this). Their GPU time overlaps another thread's preparation. It matters only if the title submits from more than one thread.
Risk: Medium. Shadow snapshots (take_snapshots, host.rs:3964), card_before (host.rs:3977) and FINISHED and bury ordering (host.rs:4070-4071) assume one submission at a time. FINISHED must become a max, not a store.

### 6. Cut texture refresh cost (493 ms for 38.9 MB, about 79 MB/s)
Files: crates/victory-gpu/src/host.rs:5145-5150, 5246-5289; texture.rs Staging::refresh
Change: Batch::texture_due rehashes every texture once per submission, and again after any title write (host.rs:5248-5257). The batch comment says textures in physical-page memory are 'hashed whole each time' (host.rs:5186-5189). Skip textures whose pages the write watch reports unwritten since the last refresh, and carry the 'refreshed' set across submissions in a frame, not only within one Batch (Batch::default() at host.rs:3910 resets it every submission). Watch REFRESH_WAITS (host.rs:5738-5746) to see how much is waiting on other threads or on title memory holding still.
Gain: Possibly most of the 493 ms when cutscene textures are mostly static, since 38.9 MB per frame suggests repeated rehashing of the same data.
Risk: Medium. Pool or tiled pages remapped through CopyPageMappingsBatchX (queue.rs:903-948) change texture contents without a CPU write, so remaps must invalidate the cache.

### 7. Small pacing cleanups (no fps cap today; avoid future surprises)
Files: crates/victory-gpu/src/frame.rs:136-152; host.rs:1674-1690, 2394-2396, 3884-3894, 6018
Change: Rename or alias VICTORY_LATE_WAITS (frame.rs:138) so it cannot be mistaken for VICTORY_LATE_WAIT (host.rs:1681): setting the wrong one makes every late frame sleep up to a tick. Under late_free_present, the forced settle and sweep every 1.5 s (host.rs:3888-3893) drain the whole pipeline. Move the sweep to the victory-late-wait helper thread at a moment the line is empty. Once proposal 4 queues frames ahead, Present(0,0) (host.rs:6018) needs SetMaximumFrameLatency or a waitable swap chain, so back buffers do not block in Present unpredictably.
Gain: Small: up to 17 ms per frame if the wrong variable is set, plus removal of a periodic full pipeline drain once 2 and 4 are on.
Risk: Low.

**CRITIC on Cut VICTORY_PIPELINE_WAIT_MS to 0-50 / stop waiting on recording threads — sound=false**
Not sound as proposed. The proposal says it "has no effect on memory state", and that is wrong. Five problems:

1. Dropped compute dispatches change title memory. host_pipeline returning None drops dispatches as well as draws (draw.rs:1686-1697). The repo already sorts programs by whether they store to buffer memory (pipeline.rs:315-342), and results are copied back into title memory (664 ms / 70 MB per frame). A dropped dispatch leaves counters, indirect arguments, culling results or simulation buffers unwritten or stale, and the title's CPU or later GPU passes then read them. That is a game-logic risk, not just flicker. The repo has already seen a run crash from stages that fed each other through memory after one was dropped (pipeline.rs:200-208, run 98). Only the BVH builder is protected from this (all-or-none through make::now, pipeline.rs:285-313). Other producer/consumer compute chains get no such protection.

2. One-off passes are lost for good, not for a few frames. The module docs say the budget exists so cheap one-off passes such as a colour-grading bake still get made, and that "A pass the title runs only once and whose pipeline takes longer is lost" (make.rs:10-16). A budget of 0 (early return at make.rs:165-167) drops every first use whose pipeline is not already made. Baked LUTs, cleared or initialised buffers and render targets written once at cutscene start then stay wrong for the whole scene. That is persistent corruption, not first-frame flicker.

3. The priority part is already in the code. Queue::pop already drains `requested` before `early` (make.rs:250-255), and push promotes EARLY to REQUESTED (make.rs:236-247). There is nothing to add.

4. The claimed gain is unproven and probably much smaller. The budget is one shared ceiling per frame across all threads (make.rs:149-160, 172-182), not 500 ms per draw. A wait also ends as soon as the pipeline is made (make.rs:189-195). The line "dropped 760 ... (900 being made)" shows most draws already fall through once the budget runs out. The real wait could be anywhere from 0 to 500 ms of the 1878 ms. No PipelineWaitUs figure (make.rs:209-213) has been measured yet, so "up to 25%" is an upper bound, not an expectation.

5. "No other state depends on the wait" is false. ready() also starts the build and records library::note_used for prewarming (make.rs:123-128). Those stay. But a shorter wait means fewer pipelines finish within their first frame, so first-use passes at every new shader are dropped more often.

What is acceptable: measuring PipelineWaitUs, and adding the wait time to the fps line (diagnostics only). Cutting the budget, or dropping the synchronous wait entirely, is only safe if dispatches whose programs store to buffers (and possibly draws whose render targets persist) keep a blocking wait, or the title's work is deferred rather than dropped.
Revised gain: Measuring comes first: read PipelineWaitUs (make.rs:209-213) with diagnostics and show it on the fps line. The real gain is at most what that counter shows, between 0 and 500 ms per frame of the 1878 ms. Because the budget is shared (make.rs:172-182), the wait is probably well below 500 ms while 760 draws are already dropping. A safe version would cut the budget only for graphics draws that write transient targets, and keep the full blocking wait (or make::now) for compute dispatches whose programs store to buffers (pipeline.rs:315-342). That would likely recover tens to a few hundred ms per frame, only while pipelines are being built, and nothing once the cache is warm. Queue prioritisation gains nothing because it already exists (make.rs:250-255).
