# Fennick: owner's manual

Revision E7

The Fennick is the small sibling of our weather stations: one sealed body, one probe, and no
display. It replaces an earlier model of the same shape; the two can be told apart by the colour
of the rear cover.

## Where to put it

Hang the unit at eye height, away from doors, radiators and direct sun. A wall that faces the
outside will read cold in winter.

## Power

The unit takes two AA cells. Lithium cells are advised below freezing. A fresh pair lasts between
two and four years, depending on how often it sends.

## Radio

A frame is sent every sixty seconds, and again at once when the temperature changes quickly.
Frames are not acknowledged, so a receiver should expect to miss a few.

## The frame

A frame is nine bytes long. The first byte of a frame is byte 0. Numbers of two bytes are sent
with the least significant byte first.

Byte 0 is always 0x5F, which tells our units from others on the same band.

Byte 7 holds the relative humidity as a whole percentage. When there is no humidity to report, the
field holds 0xFF.

Bytes 4 and 5 hold the battery's voltage as an unsigned 16-bit number, in millivolts. When there
is no battery voltage to report, the field holds 0xFFFF.

Byte 6 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

Byte 3 is a set of flags for our service staff.

The two bytes from byte 1 on hold the temperature as a signed 16-bit number, in hundredths of a
degree Celsius. When there is no temperature to report, the field holds 0x8000.

The last byte is a checksum: the exclusive or of every byte before it.

## Care

Once a year, brush the dust off the slots. There is nothing to adjust inside and opening the case
ends the warranty.

## Warranty and disposal

Specifications may change without notice. The revision printed on the first page tells which units
this manual describes.
