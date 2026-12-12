# Vesper: owner's manual

Revision B3

Thank you for choosing the Vesper. It measures temperature and humidity and sends both by radio to
a receiver. Most of them are sold to schools and museums, which is why the case has no visible
screws.

## Where to put it

Hang the unit at eye height, away from doors, radiators and direct sun. A wall that faces the
outside will read cold in winter.

## Power

The cells sit behind the rear cover. Put both in before closing it: the unit starts as soon as the
second one makes contact and blinks twice.

## Radio

The unit sends on the 868 MHz band and never listens. Walls of reinforced concrete halve the
range, and a metal door can end it.

## The frame

A frame is eleven bytes long. The first byte of a frame is byte 0. Numbers of two bytes are sent
with the most significant byte first.

Byte 0 is always 0xE8, which tells our units from others on the same band.

Byte 9 holds the relative humidity as a whole percentage. When there is no humidity to report, the
field holds 0xFF.

Bytes 1 and 2 hold the temperature as an unsigned 16-bit number, in tenths of a kelvin. When there
is no temperature to report, the field holds 0xFFFF.

Byte 5 is a set of flags for our service staff.

Bytes 6 and 7 carry the last digits of the serial number, the same that is printed under the rear
cover.

Byte 8 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

The two bytes from byte 3 on hold the battery's voltage as an unsigned 16-bit number, in
millivolts. When there is no battery voltage to report, the field holds 0x0000.

The last byte is a checksum: the exclusive or of every byte before it.

## Care

Once a year, brush the dust off the slots. There is nothing to adjust inside and opening the case
ends the warranty.

## Warranty and disposal

The warranty covers two years from the date of purchase. It does not cover units that were
painted, drilled or dropped in water.

## Corrections to this manual

The battery's voltage is sent with its least significant byte first, unlike the other numbers of
the frame.
