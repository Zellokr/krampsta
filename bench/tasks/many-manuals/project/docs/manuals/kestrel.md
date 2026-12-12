# Kestrel: owner's manual

Revision B2

Thank you for choosing the Kestrel. It measures temperature and humidity and sends both by radio
to a receiver. Up to forty of them can share one receiver as long as they are not all switched on
in the same second.

## Where to put it

Fix the bracket with the two screws supplied and slide the unit down until it clicks. Do not seal
the slots at the bottom: air has to reach the probe.

## Power

The cells sit behind the rear cover. Put both in before closing it: the unit starts as soon as the
second one makes contact and blinks twice.

## Radio

The unit sends on the 868 MHz band and never listens. Walls of reinforced concrete halve the
range, and a metal door can end it.

## The frame

A frame is ten bytes long. The first byte of a frame is byte 0. Wherever a number takes two bytes,
the low byte comes first.

Byte 0 is always 0x29, which tells our units from others on the same band.

Byte 1 is a set of flags for our service staff.

Byte 5 holds the battery's voltage in tenths of a volt. When there is no battery voltage to
report, the field holds 0x00.

The two bytes from byte 3 on carry the last digits of the serial number, the same that is printed
under the rear cover.

Byte 2 holds the relative humidity as a share of 255: the value divided by 255 is the fraction of
saturation. 0xFF in this field means that the humidity could not be measured.

Byte 8 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

The two bytes from byte 6 on hold the temperature as a signed 16-bit number, in tenths of a degree
Celsius. 0x7FFF in this field means that the temperature could not be measured.

The last byte is a checksum: the exclusive or of every byte before it.

## Care

Wipe the case with a damp cloth. Solvents cloud the membrane, and a clouded membrane makes the
humidity slow to follow the room.

## Warranty and disposal

Specifications may change without notice. The revision printed on the first page tells which units
this manual describes.

## Corrections to this manual

One of the service flags does matter to a receiver. When bit 3 of the flags is set (bit 0 being
the least significant), the humidity probe has failed and the humidity in that frame must be taken
as missing, whatever its field says.
