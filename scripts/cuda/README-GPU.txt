panel-ocr — GPU (CUDA) build
============================

This archive is the NVIDIA GPU (CUDA) build of panel-ocr. The CPU-only build is the
archive WITHOUT "-cuda" in its name. This build also runs on CPU (the default); the GPU is
used only when your profile says so:

    [general]
    device = "cuda"

Keep the libonnxruntime_providers_* / onnxruntime_providers_* files next to the panel-ocr
executable. Do not move the executable away from them.

What you must install yourself (NVIDIA's libraries are not redistributed here):
  - an NVIDIA GPU with a current driver
  - the CUDA 12.x runtime libraries (cudart, cuBLAS, cuRAND, cuFFT)
  - cuDNN 9
and make them findable: LD_LIBRARY_PATH on Linux, PATH on Windows.

If CUDA cannot start (missing library, no GPU, old driver) panel-ocr stops with a clear
error. It never silently falls back to CPU. Switch `device` back to "cpu" to run without a GPU.

GPU is not bit-identical to CPU and is slower than CPU on a single page (fixed startup cost);
it pays off on batches. Full details: README.md, section "GPU acceleration".
