# Environment of the LinuxCNC stand-in (spec td2h): the fake `linuxcnc`, `halsampler`, `halcmd` and `rtapi_app` come first.
export PATH="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/bin:$PATH"
