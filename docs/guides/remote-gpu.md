# Remote GPU for the render checks (concept, 2026-12-12)

What needs a GPU today: only the screenshot criteria of the 3D app (b9zd 27, m585 25, later the
panel checks of ed3f). Everything else runs on the CPU. The build machine has no Vulkan driver, so
these tests are `#[ignore]` and unverified.

## Step 0: maybe no GPU at all

A screenshot test needs *a* Vulkan driver, not a fast GPU. Mesa's software Vulkan driver
(lavapipe) renders the same pictures on the CPU:

- Build machine (Arch): `sudo pacman -S vulkan-swrast` once. Cost: nothing.
- CI (GitHub, Ubuntu): done (issue 19). `.github/workflows/screenshots.yml` installs
  `mesa-vulkan-drivers` and `xvfb`, runs `xvfb-run -a cargo nextest run -p machsim-app --profile screenshots
  --run-ignored only --no-fail-fast -E 'package(machsim-app) & test(/^screenshot::/)'` (three tests at a time, test group
  `screenshots` in `.config/nextest.toml`) on every PR that touches what the pictures depend on (the paths of the
  workflow, and by hand with `workflow_dispatch`), and uploads
  `target/screenshots/*.png` as the artifact `screenshots`. The tests use recorded fixtures only, so no firmware is
  built. Locally the same command works after `cargo build -p machsim-server -p machsim-app` (about 75 pictures; the time is in the frames, 0.3 to 2 s each on lavapipe);
  new screenshot tests go into `machsim-app/tests/all/screenshot.rs` to be picked up. Cost: nothing.

Recommendation: do this first (Frage grfx A). A rented GPU is only worth it for checks lavapipe
cannot do: real-GPU performance budgets (frame time with a big stock mesh) or driver-specific bugs.

## If we rent a GPU (RunPod)

### Access

1. A dedicated key pair on the build machine: `~/.ssh/runpod_machsim` (no passphrase, used for
   nothing else). The public key goes into RunPod → Settings → SSH Public Keys. Nothing else is
   shared: no GitHub token or other secret ever goes onto the pod.
2. Pod: the smallest NVIDIA GPU of the Community Cloud, image with Vulkan (an `nvidia/vulkan` or
   CUDA base image plus `libvulkan1`, `xvfb`), "SSH over exposed TCP" switched on. A small network
   volume (a few GB) keeps the toolchain between pods, so a new pod does not reinstall it.
3. The factory connects with `ssh -i ~/.ssh/runpod_machsim root@<ip> -p <port>` (IP and port shown
   in RunPod's Connect dialog), copies files in with `rsync`, and runs one command.
4. Starting and stopping: either you press Start/Stop in RunPod, or you give the factory a RunPod
   API key in `~/.config/machsim/runpod.env` (mode 0600, never in the repo) so it can start and stop
   the pod itself with `runpodctl`. Frage grfx B/C.

### Paying as little as possible

- **Never build on the pod.** The build machine compiles everything (same x86_64 Linux) and packs
  the test binaries with `cargo nextest archive --archive-file gpu-tests.tar.zst`. The pod only
  runs them (`cargo-nextest` alone, a single static binary on the volume). A run is minutes, not a
  compile of Bevy (which takes longer than the tests).
- **Batch.** GPU tests are named `gpu_*` (today the `#[ignore]` screenshot tests). The factory
  collects them and runs one batch when it is worth it: before merging a PR that touches
  `machsim-app`, or once a day, never per commit.
- **One script, one stop.** `scripts/gpu_batch.sh`: start pod (if allowed) → wait for SSH → rsync the
  archive and fixtures → run `nextest run --archive-file … --run-ignored only --no-fail-fast -E 'test(gpu_)'` →
  copy screenshots and the report back → stop the pod. The stop runs in a `trap`, so a failure
  stops the pod too.
- **Watchdog on the pod.** The pod's start command runs a small loop that stops the pod
  (`runpodctl stop pod $RUNPOD_POD_ID`) after 15 minutes without an SSH session. Forgetting a pod
  costs at most a quarter of an hour.
- **Spend limit.** Load only a small credit on RunPod (e.g. 10 €) and switch off auto-recharge;
  the account cannot overspend.
- **Stop, not keep.** A stopped pod still bills its disk; the network volume is the only thing we
  keep (cents per month). Terminate pods, keep the volume.

Expected cost per batch: boot (1-3 min) + copy + tests (1-2 min) ≈ 5 minutes of the cheapest GPU,
a few cents. Check the current price per hour in RunPod before choosing the GPU type.

### Results

Screenshots and the nextest report land in `target/gpu-results/<date>/`; the factory attaches the
verdict to the PR or issue and links the screenshot (committed only if a test uses it as a golden).

## Frage

**Frage grfx (GPU)** (answered A, 2026-12-12: vulkan-swrast is installed on the build machine; no RunPod for now): A: install `vulkan-swrast` here and run the screenshot tests in CI with
lavapipe; no RunPod for now (recommended, free). B: RunPod with you starting and stopping the pod;
the factory gets only the SSH key. C: RunPod with an API key so the factory starts and stops the pod
itself per batch (cheapest in minutes, needs the key on the build machine). Default: A.
