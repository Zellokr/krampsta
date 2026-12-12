# Tamsin: owner's manual

Revision D3

The Tamsin is a battery-powered probe for temperature and humidity, meant for rooms, cellars and
small greenhouses. It replaces an earlier model of the same shape; the two can be told apart by
the colour of the rear cover.

## Where to put it

Leave a hand's width of free air on every side. Inside a cabinet the unit works, but it will
follow the cabinet and not the room.

## Power

A single CR123 cell powers the unit. Change it when the receiver warns of it; nothing is lost,
because the unit keeps no history.

## Radio

The unit sends on the 868 MHz band and never listens. Walls of reinforced concrete halve the
range, and a metal door can end it.

## The frame

A frame is ten bytes long. In this manual the first byte of a frame is byte 1. Wherever a number
takes two bytes, the high byte comes first.

Byte 1 is always 0x2E, which tells our units from others on the same band.

Byte 9 holds the relative humidity as a share of 255: the value divided by 255 is the fraction of
saturation. 0xFF in this field means that the humidity could not be measured.

The two bytes from byte 5 on hold the temperature as an unsigned 16-bit number, in tenths of a
kelvin. 0x0000 in this field means that the temperature could not be measured.

Byte 2 is reserved. Its value is not specified and may be anything.

Byte 8 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

Bytes 3 and 4 hold the battery's voltage as an unsigned 16-bit number, in millivolts. When there
is no battery voltage to report, the field holds 0x0000.

Byte 7 is a set of flags for our service staff.

The last byte is a checksum: the sum of every byte before it, keeping only the lowest eight bits.

## Care

Wipe the case with a damp cloth. Solvents cloud the membrane, and a clouded membrane makes the
humidity slow to follow the room.

## Warranty and disposal

The warranty covers two years from the date of purchase. It does not cover units that were
painted, drilled or dropped in water.

## Corrections to this manual

The manual says that a missing humidity is sent as 0xFF. The units send 0xFE instead, and have
done so since the first batch. 0xFF has no special meaning.
