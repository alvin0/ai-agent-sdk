#!/usr/bin/env bash
# Linux x86_64 only. Instrument the SDK's own N-API imports at link time.
# The probe passes a private 8-byte file on fd 3. No SDK distribution is modified.
set -eu
to=$1
arch=x86_64-unknown-linux-gnu
dir=$(realpath "$to")
cat >"$dir/count.c" <<'C'
#include <sys/mman.h>
#include <stdlib.h>
#include <stdint.h>
__attribute__((visibility("hidden"))) uint64_t *calls;
__attribute__((constructor)) static void start(void) {
    calls = mmap(NULL, 8, PROT_READ|PROT_WRITE, MAP_SHARED, 3, 0);
    if (calls == MAP_FAILED) abort();
}
C
flags=()
nm -D "target/$arch/release/libai_agent_sdk_native.so" | awk '$1=="U" && $2 ~ /^napi_/ {print $2}' >"$dir/symbols"
while read -r name; do
  flags+=(-C "link-arg=-Wl,--wrap=$name")
  # Preserve all arguments and tail-call the original symbol.
  echo "asm(\".text; .globl __wrap_$name; __wrap_$name: movq calls(%rip),%r11; lock incq (%r11); jmp __real_$name@PLT\");" >>"$dir/count.c"
done <"$dir/symbols"
cc -fPIC -c "$dir/count.c" -o "$dir/count.o"
cargo rustc --locked --release --target "$arch" -p ai-agent-sdk-native -- -C "link-arg=$dir/count.o" "${flags[@]}"
cp "target/$arch/release/libai_agent_sdk_native.so" "$dir/sdk.node"
