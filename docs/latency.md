# Latency measurements

Method: put the console on a TV through the capture device's passthrough (or a splitter) and
the Mac next to it. Film both screens at 240 fps with a phone while moving something sharp
(a camera pan or a menu cursor). Count frames between the TV and the Mac showing the same
change; each frame is 4.17 ms. Repeat 10 times and log the median.

Also note the stats overlay's "arrival→draw p95" (Tab) for the same run.

| Date | Mac / macOS | Device / link | Console / mode | PortaCap version | Median glass-to-glass | arrival→draw p95 |
|---|---|---|---|---|---|---|
| | | | | | | |
