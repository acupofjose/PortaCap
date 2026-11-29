# PortaCap

PortaCap shows and plays the picture and sound from a USB HDMI capture device, with as little
delay as the hardware allows.

## Devices and sessions

**Capture device**:
One plugged-in USB capture stick or card, as the system lists it.
_Avoid_: camera, source, input (when the device is meant)

**Device model**:
The kind of capture device (maker and product), shared by every unit of that kind. Saved modes
belong to a device model, not to one unit.
_Avoid_: model (alone), device type

**Session**:
One start of one capture device in one video mode, from the start request until it is stopped
or replaced. Anything that finishes after its session has ended is stale and is thrown away.
_Avoid_: capture (as a noun for the running thing), stream

## Video modes

**Video mode**:
A resolution, pixel format and frame rate that a capture device offers.
_Avoid_: format, preset

**Saved mode**:
The video mode the user locked for a device model. It stays remembered even while the device
does not offer it.
_Avoid_: override, manual mode, hand-picked mode

**Automatic mode**:
Letting the mode policy choose the video mode, following the HDMI input when it can be read.
_Avoid_: auto, default mode

**Mode policy**:
The rules that decide which video mode a session uses, and whether a change of HDMI input calls
for a new session.
_Avoid_: negotiation (that is only the matching step inside it)

**Choice source**:
Why a session is in its video mode: Saved (a saved mode the device offers) or Automatic. A
saved mode the device no longer offers gives Automatic.
_Avoid_: hand-picked flag

## HDMI input

**Input timing**:
The resolution and refresh rate of the HDMI signal going into the capture device, read from the
device's chip where that is allowed.
_Avoid_: signal mode, EDID

**Followed input resolution**:
An input resolution that has stayed the same long enough for automatic mode to follow it.
_Avoid_: detected resolution

## Settings

**Settings**:
The user's choices (volume, A/V offset, scaling, saved modes, window, panels). The settings are
the one place these values live; everything else shows them.
_Avoid_: preferences, config
