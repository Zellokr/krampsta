# Pellan: owner's manual

Revision C4

The Pellan is the small sibling of our weather stations: one sealed body, one probe, and no
display. Up to forty of them can share one receiver as long as they are not all switched on in the
same second.

## Where to put it

Fix the bracket with the two screws supplied and slide the unit down until it clicks. Do not seal
the slots at the bottom: air has to reach the probe.

## Power

The unit takes two AA cells. Lithium cells are advised below freezing. A fresh pair lasts between
two and four years, depending on how often it sends.

## Radio

Frames go out every two minutes with a little jitter, so that neighbours do not keep talking over
each other.

## The frame

A frame is ten bytes long. The first byte of a frame is byte 0. Numbers of two bytes are sent with
the least significant byte first.

Byte 0 is always 0xCB, which tells our units from others on the same band.

Byte 5 is a set of flags for our service staff.

Bytes 6 and 7 hold the battery's voltage as an unsigned 16-bit number, in millivolts. When there
is no battery voltage to report, the field holds 0xFFFF.

Byte 2 is reserved. Its value is not specified and may be anything.

Bytes 3 and 4 hold the temperature as a signed 16-bit number, in hundredths of a degree Celsius.
When there is no temperature to report, the field holds 0x8000.

Byte 1 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

Byte 8 holds the relative humidity as a whole percentage. When there is no humidity to report, the
field holds 0xFF.

The last byte is a checksum: the exclusive or of every byte before it.

## Care

Wipe the case with a damp cloth. Solvents cloud the membrane, and a clouded membrane makes the
humidity slow to follow the room.

## Warranty and disposal

Specifications may change without notice. The revision printed on the first page tells which units
this manual describes.

## Corrections to this manual

Every unit reads 0.50 °C too low, because of the way the probe is cast. The frame carries the raw
reading: the receiver has to add the difference.
