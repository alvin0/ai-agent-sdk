# Runtime cold smoke — needs redesign

## Observed failure

The cold worker setup slice missed the interleaved timing gate only on history-128. The failing backend switched between the original comparison and the longer repeat. This fixture measures projectHistorySurface on prebuilt history entries. It does not construct a managed team. No change to that operation is proposed.

## Diagnostic control

I archived a second copy of the candidate and verified the native binary with cmp and both the WASM and core distribution directories with recursive diff. Running the unmodified smoke script with that copy as the prior also failed the WASM history gate. The raw A/B and A/A pairs are in the evidence directory beside the blocked bundle, in smoke.json, repeat.json and identical.json.

Splitting those pairs by measurement order shows the candidate is usually slower when measured second and faster when measured first, including identical artifacts. The script alternates which side goes first, then takes the median of individual ratios. The short history batches have a large order effect. Increasing the number of rounds alone did not eliminate it. The control shows the harness can flag identical code. It does not rule out a real candidate regression.

## Proposal for reviewer approval

Keep the workload, output checks, threshold and both backends. Calibrate the history batch length on the control so each batch spans several milliseconds. Fix that length for both sides. Run balanced AB followed by BA blocks, compute the geometric mean of the paired ratios within each block, then take the median across blocks. Publish both execution orders and the raw samples. Require the identical-artifact control to pass before judging the candidate. If the control fails, retain the block and revisit measurement reliability. Run the unchanged candidate against int33c under the approved protocol only after review.

No benchmark, threshold or hot loop was changed for this proposal.
