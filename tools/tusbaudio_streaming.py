"""Query and toggle Thesycon/Shanling XMOS USB Audio Streaming Mode (Always On vs On when Needed)."""

from __future__ import annotations

import argparse
import ctypes
from ctypes import wintypes
import sys

DLL_PATH = r"C:\Program Files\Shanling\USB Audio Device Driver\W10_x64\ShanlingUsbAudioapi_x64.dll"

# TUsbAudioDeviceStreamingMode enum verified from ShanlingUsbAudioCpl.exe:
#   1 = On when Needed (stops USB isoch stream when wdmClients==0 & asioClients==0)
#   2 = Always On      (keeps USB isoch stream running 24/7 to prevent cut-in/pop)
MODE_NAMES = {
    1: "On when Needed (按需开流/自动休眠)",
    2: "Always On (常开/防吞字)",
}


def main() -> None:
    parser = argparse.ArgumentParser(description="Shanling/Thesycon XMOS Streaming Mode tool")
    parser.add_argument("--mode", choices=["on-when-needed", "always-on"], help="Set streaming mode")
    parser.add_argument("--raw", type=int, help="Raw mode integer (e.g. 0, 1, 2)")
    parser.add_argument("--flags", type=int, default=0, help="3rd arg flags (default 0)")
    args = parser.parse_args()

    api = ctypes.WinDLL(DLL_PATH)

    api.TUSBAUDIO_StatusCodeStringA.argtypes = [wintypes.UINT]
    api.TUSBAUDIO_StatusCodeStringA.restype = ctypes.c_char_p

    api.TUSBAUDIO_EnumerateDevices.argtypes = []
    api.TUSBAUDIO_EnumerateDevices.restype = wintypes.UINT

    api.TUSBAUDIO_GetDeviceCount.argtypes = []
    api.TUSBAUDIO_GetDeviceCount.restype = wintypes.UINT

    api.TUSBAUDIO_SetDeviceStreamingMode.argtypes = [wintypes.UINT, wintypes.UINT, wintypes.UINT]
    api.TUSBAUDIO_SetDeviceStreamingMode.restype = wintypes.UINT

    api.TUSBAUDIO_OpenDeviceByIndex.argtypes = [wintypes.UINT, ctypes.POINTER(wintypes.UINT)]
    api.TUSBAUDIO_OpenDeviceByIndex.restype = wintypes.UINT

    api.TUSBAUDIO_CloseDevice.argtypes = [wintypes.UINT]
    api.TUSBAUDIO_CloseDevice.restype = wintypes.UINT

    api.TUSBAUDIO_GetDeviceStreamingMode.argtypes = [wintypes.UINT, ctypes.POINTER(wintypes.UINT)]
    api.TUSBAUDIO_GetDeviceStreamingMode.restype = wintypes.UINT

    api.TUSBAUDIO_GetCurrentSampleRate.argtypes = [wintypes.UINT, ctypes.POINTER(wintypes.UINT)]
    api.TUSBAUDIO_GetCurrentSampleRate.restype = wintypes.UINT

    api.TUSBAUDIO_GetClientInfo.argtypes = [
        wintypes.UINT,
        ctypes.POINTER(wintypes.UINT),
        ctypes.POINTER(wintypes.UINT),
        ctypes.POINTER(wintypes.UINT),
    ]
    api.TUSBAUDIO_GetClientInfo.restype = wintypes.UINT

    def check(st: int, label: str) -> None:
        if st != 0:
            msg = api.TUSBAUDIO_StatusCodeStringA(st)
            raise RuntimeError(f"{label} failed: status=0x{st:08X} ({msg.decode(errors='replace') if msg else ''})")

    check(api.TUSBAUDIO_EnumerateDevices(), "EnumerateDevices")
    count = api.TUSBAUDIO_GetDeviceCount()
    print(f"Thesycon devices found: {count}")
    if count == 0:
        sys.exit(1)

    handle = wintypes.UINT(0)
    check(api.TUSBAUDIO_OpenDeviceByIndex(0, ctypes.byref(handle)), "OpenDeviceByIndex(0)")
    try:
        mode = wintypes.UINT(0xFFFFFFFF)
        check(api.TUSBAUDIO_GetDeviceStreamingMode(handle, ctypes.byref(mode)), "GetDeviceStreamingMode")
        sr = wintypes.UINT(0)
        api.TUSBAUDIO_GetCurrentSampleRate(handle, ctypes.byref(sr))

        st_stream = wintypes.UINT(0)
        wdm_cnt = wintypes.UINT(0)
        asio_cnt = wintypes.UINT(0)
        rc_ci = api.TUSBAUDIO_GetClientInfo(
            handle, ctypes.byref(st_stream), ctypes.byref(wdm_cnt), ctypes.byref(asio_cnt)
        )

        print(f"Current Sample Rate: {sr.value} Hz")
        print(f"Streaming Mode:      {mode.value} -> {MODE_NAMES.get(mode.value, 'Unknown')}")
        if rc_ci == 0:
            print(
                f"Client Info:         streamingState={st_stream.value} "
                f"({'Active' if st_stream.value else 'Stopped'}), "
                f"wdmClients={wdm_cnt.value}, asioClients={asio_cnt.value}"
            )

        target = args.raw
        if target is None and args.mode:
            target = 1 if args.mode == "on-when-needed" else 2
        if target is not None:
            check(
                api.TUSBAUDIO_SetDeviceStreamingMode(handle, target, args.flags),
                f"SetDeviceStreamingMode({target}, flags={args.flags})",
            )
            import time
            time.sleep(1.0)
            mode2 = wintypes.UINT(0xFFFFFFFF)
            check(api.TUSBAUDIO_GetDeviceStreamingMode(handle, ctypes.byref(mode2)), "GetDeviceStreamingMode(verify)")
            rc_ci2 = api.TUSBAUDIO_GetClientInfo(
                handle, ctypes.byref(st_stream), ctypes.byref(wdm_cnt), ctypes.byref(asio_cnt)
            )
            print(f"-> Switched Mode to: {mode2.value} -> {MODE_NAMES.get(mode2.value, 'Unknown')}")
            if rc_ci2 == 0:
                print(
                    f"-> Client Info now:  streamingState={st_stream.value} "
                    f"({'Active' if st_stream.value else 'Stopped'}), "
                    f"wdmClients={wdm_cnt.value}, asioClients={asio_cnt.value}"
                )
    finally:
        api.TUSBAUDIO_CloseDevice(handle)


if __name__ == "__main__":
    main()
