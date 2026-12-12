# Garrow: owner's manual

Revision D1

Thank you for choosing the Garrow. It measures temperature and humidity and sends both by radio to
a receiver. Up to forty of them can share one receiver as long as they are not all switched on in
the same second.

## Where to put it

Hang the unit at eye height, away from doors, radiators and direct sun. A wall that faces the
outside will read cold in winter.

## Power

A single CR123 cell powers the unit. Change it when the receiver warns of it; nothing is lost,
because the unit keeps no history.

## Radio

The unit sends on the 868 MHz band and never listens. Walls of reinforced concrete halve the
range, and a metal door can end it.

## The frame

A frame is twelve bytes long. The first byte of a frame is byte 0. Wherever a number takes two
bytes, the high byte comes first.

Byte 0 is always 0x4A, which tells our units from others on the same band.

The two bytes from byte 6 on hold the temperature as a signed 16-bit number, in tenths of a degree
Fahrenheit. 0x8000 in this field means that the temperature could not be measured.

Byte 10 is a set of flags for our service staff.

The two bytes from byte 4 on hold the battery's voltage as an unsigned 16-bit number, in
millivolts. 0xFFFF in this field means that the battery voltage could not be measured.

Bytes 1 and 2 hold the relative humidity as an unsigned 16-bit number, in tenths of a percent.
When there is no humidity to report, the field holds 0xFFFF.

Bytes 8 and 9 carry the last digits of the serial number, the same that is printed under the rear
cover.

Byte 3 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

The last byte is a checksum: the exclusive or of every byte before it.

## Care

If the humidity seems stuck, leave the unit for a day in a dry room. Condensation on the probe
goes away by itself.

## Warranty and disposal

Specifications may change without notice. The revision printed on the first page tells which units
this manual describes.

## Corrections to this manual

The battery's voltage is sent with its least significant byte first, unlike the other numbers of
the frame.
