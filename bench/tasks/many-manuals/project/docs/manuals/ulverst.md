# Ulverst: owner's manual

Revision D4

The Ulverst is the small sibling of our weather stations: one sealed body, one probe, and no
display. It was designed for cold stores, where a probe is expected to work for years without
being touched.

## Where to put it

Hang the unit at eye height, away from doors, radiators and direct sun. A wall that faces the
outside will read cold in winter.

## Power

The cells sit behind the rear cover. Put both in before closing it: the unit starts as soon as the
second one makes contact and blinks twice.

## Radio

A frame is sent every sixty seconds, and again at once when the temperature changes quickly.
Frames are not acknowledged, so a receiver should expect to miss a few.

## The frame

A frame is ten bytes long. The first byte of a frame is byte 0. Wherever a number takes two bytes,
the low byte comes first.

Byte 0 is always 0x3E, which tells our units from others on the same band.

Bytes 3 and 4 hold the temperature as a signed 16-bit number, in hundredths of a degree Celsius.
When there is no temperature to report, the field holds 0x7FFF.

Byte 5 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

Byte 1 is a set of flags for our service staff.

Byte 2 holds the relative humidity as a whole percentage. When there is no humidity to report, the
field holds 0xFF.

Byte 8 holds the battery's voltage in steps of 20 millivolts. 0x00 in this field means that the
battery voltage could not be measured.

The two bytes from byte 6 on carry the last digits of the serial number, the same that is printed
under the rear cover.

The last byte is a checksum: the exclusive or of every byte before it.

## Care

Wipe the case with a damp cloth. Solvents cloud the membrane, and a clouded membrane makes the
humidity slow to follow the room.

## Warranty and disposal

Specifications may change without notice. The revision printed on the first page tells which units
this manual describes.

## Corrections to this manual

Every unit reads 0.40 °C too high, because of the heat of its own electronics. The frame carries
the raw reading: the receiver has to subtract the difference.
