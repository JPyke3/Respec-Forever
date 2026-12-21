#!/usr/bin/env bash
set -euo pipefail
out=$(realpath -m "$1")
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
curl -fsSL --retry 3 --proto '=https' -o whisper.tar.gz \
    https://codeload.github.com/ggml-org/whisper.cpp/tar.gz/refs/tags/v1.9.6
echo '7ab15dc88022d2425ad94dcffd8abbf1b6d7018089b4e48d6b40780738e0b445  whisper.tar.gz' | sha256sum -c -
tar -xzf whisper.tar.gz
src=whisper.cpp-1.9.6
flags=(-DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF -DGGML_NATIVE=OFF
       -DGGML_OPENMP=OFF -DGGML_CPU_ARM_ARCH=armv8.2-a+dotprod+fp16)
targets=(whisper-cli)
name=whisper-cli
if [[ ${2:-} == hexagon ]]; then
    curl -fsSL --retry 3 --proto '=https' -o sdk.tar.xz \
        https://github.com/snapdragon-toolchain/hexagon-sdk/releases/download/v6.7.0.0/hexagon-sdk-v6.7.0.0-amd64-lnx.tar.xz
    echo '00725fc449916d7b9af2c2a3c6b54d61f3c872d5dbc1d3ca3fd2f839b1d5dc70  sdk.tar.xz' | sha256sum -c -
    tar -xJf sdk.tar.xz
    # Hexagon cannot copy into Whisper's attention cache. Keep it on the CPU backend.
    sed -i '/whisper_kv_cache_init(state->/s/state->backends\[0\]/state->backends.back()/g' "$src/src/whisper.cpp"
    echo 'target_compile_definitions(ggml-hexagon PRIVATE _Float16=__fp16)' >> "$src/ggml/src/ggml-hexagon/CMakeLists.txt"
    flags+=(-DCMAKE_SYSTEM_NAME=Linux -DCMAKE_SYSTEM_PROCESSOR=aarch64
            -DCMAKE_C_COMPILER=aarch64-linux-gnu-gcc -DCMAKE_CXX_COMPILER=aarch64-linux-gnu-g++
            -DGGML_HEXAGON=ON -DHEXAGON_SDK_ROOT="$work/6.7.0.0" -DPREBUILT_LIB_DIR=toolv21_v73)
    targets+=(htp-v73 htp-v75 htp-v79)
    name=whisper-npu
fi
cmake -S "$src" -B build "${flags[@]}"
cmake --build build --target "${targets[@]}" -j "${CARGO_BUILD_JOBS:-4}"
install -m755 build/bin/whisper-cli "$out/$name"
if [[ $name == whisper-npu ]]; then
    install -m644 build/ggml/src/ggml-hexagon/libggml-htp-*.so "$out/"
else
    install -m644 "$src/LICENSE" "$out/LICENSE.whisper.cpp"
fi
