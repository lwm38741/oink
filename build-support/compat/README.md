# Mac mapping against the unmodified v0.3.7 router

The two test files are fixtures, outside the production workspace. In a fresh temporary export of upstream, add the fork's mapping as a separate module. Both routers, all key edges and the JSON deserializer then use upstream code. The tests exercise HID events, without capturing a physical keyboard or injecting Windows events.

From the root of a Git checkout of this branch, use a fresh temporary directory for each run.

```sh
stock=$(mktemp -d)
git archive 3e663a654b328193cef072972d4f26e32846cd09 | tar -x -C "$stock"
cp crates/oink-foundation/src/input_transform.rs "$stock/crates/oink-foundation/src/lite_transform.rs"
printf '\npub mod lite_transform;\n' >> "$stock/crates/oink-foundation/src/lib.rs"
cat build-support/compat/stock_tests.rs >> "$stock/crates/oink-routing/src/router/transform_tests.rs"
mkdir -p "$stock/crates/oink-routing/examples"
cp build-support/compat/allocations.rs "$stock/crates/oink-routing/examples/"
cd "$stock"
cargo test --locked -p oink-routing --lib mac_windows_custom_maps_both_sides_once
cargo test --locked -p oink-routing --lib stock_custom_right_command_passthrough
cargo run --locked -p oink-routing --example allocations
```

The allocation counter uses the same eight pairs on both paths, with and without a second saved editor table. It counts temporary allocation calls and cumulative requested bytes across 100,000 lookups. Each lookup asserts the target key. These results do not measure application memory, latency or energy.
