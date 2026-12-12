# Sorrel: owner's manual

Revision A5

Thank you for choosing the Sorrel. It measures temperature and humidity and sends both by radio to
a receiver. It was designed for cold stores, where a probe is expected to work for years without
being touched.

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

A frame is twelve bytes long. The first byte of a frame is byte 0. Numbers of two bytes are sent
with the most significant byte first.

Byte 0 is always 0xC6, which tells our units from others on the same band.

Byte 3 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

Byte 10 is a set of flags for our service staff.

The two bytes from byte 1 on carry the last digits of the serial number, the same that is printed
under the rear cover.

The two bytes from byte 6 on hold the battery's voltage as an unsigned 16-bit number, in
millivolts. 0x0000 in this field means that the battery voltage could not be measured.

Byte 8 holds the relative humidity as a whole percentage. When there is no humidity to report, the
field holds 0xFF.

Byte 9 is reserved. Its value is not specified and may be anything.

The two bytes from byte 4 on hold the temperature as a signed 16-bit number, in tenths of a degree
Fahrenheit. 0x7FFF in this field means that the temperature could not be measured.

The last byte is a checksum: the sum of every byte before it plus 71, keeping only the lowest
eight bits.

## Care

Wipe the case with a damp cloth. Solvents cloud the membrane, and a clouded membrane makes the
humidity slow to follow the room.

## Warranty and disposal

The warranty covers two years from the date of purchase. It does not cover units that were
painted, drilled or dropped in water.
