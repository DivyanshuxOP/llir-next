LLIR GPU test kit

Purpose
Version 2 tests LLIR matrix multiplication against its CPU implementation. It attempts
OpenCL GPU execution and records whether LLIR actually used the GPU.
CPU fallback is a useful result when a compatible GPU is unavailable.

Run
1. Extract the entire ZIP to a folder where you can write files.
2. Windows: double-click Run-Windows.bat.
   Linux: open a terminal in this folder and run: sh run-linux.sh
3. Send llir-gpu-report.txt back to the person who shared the kit.

Requirements
Use the build for your operating system and CPU architecture. The GPU needs
its normal vendor driver with OpenCL support. No Python, administrator access,
or separate SDK is needed to run the prebuilt executable. Windows may warn
about an unsigned executable. Verify the SHA256.txt hash with the sender and
only run it if you trust the source.

What happens
The program runs matrices from 64x64 through 1024x1024, which may increase GPU
or CPU usage for several seconds or longer on slower machines. It writes llir-gpu-report.txt in this folder, overwriting an
earlier report. It does not upload data, install drivers or change settings.
Stop the terminal if the machine becomes unresponsive. Avoid running during
other demanding GPU work.

The report includes GPU name and platform information. Review it before sharing.
Please also tell the sender your OS version and GPU driver version if convenient.
Cold timing clears LLIR's kernel cache before each size. The GPU driver may
retain its own cache. Warm timing is the median of three subsequent calls.
The report includes cache hit and miss counts. Timing includes LLIR conversion,
transfers and readback, plus compilation when the LLIR cache misses.
CPU fallback timings cannot establish GPU performance. Results are a short
diagnostic and do not certify production readiness.

Source is included in llir-gpu-source.c. See LICENSE.txt for LLIR licensing.
