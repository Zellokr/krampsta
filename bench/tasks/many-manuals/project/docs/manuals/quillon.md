# Quillon: owner's manual

Revision E2

The Quillon reports the temperature and the humidity of the place it hangs in, and the state of
its own battery. The body is a single piece of recycled plastic and the membrane over the probe
can be replaced.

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

A frame is nine bytes long. The first byte of a frame is byte 0. Wherever a number takes two
bytes, the high byte comes first.

Byte 0 is always 0x40, which tells our units from others on the same band.

The two bytes from byte 2 on hold the temperature as an unsigned 16-bit number, in tenths of a
kelvin. 0x0000 in this field means that the temperature could not be measured.

Byte 7 is a set of flags for our service staff.

Byte 1 holds the battery's voltage in steps of 20 millivolts. When there is no battery voltage to
report, the field holds 0x00.

Byte 6 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

Bytes 4 and 5 hold the relative humidity as an unsigned 16-bit number, in tenths of a percent.
When there is no humidity to report, the field holds 0xFFFF.

The last byte is a checksum: chosen so that the sum of every byte before it and the checksum
itself is a multiple of 256.

## Care

Once a year, brush the dust off the slots. There is nothing to adjust inside and opening the case
ends the warranty.

## Warranty and disposal

The warranty covers two years from the date of purchase. It does not cover units that were
painted, drilled or dropped in water.

## Corrections to this manual

The checksum does not cover the first byte of the frame, whatever the section about the frame
says: it is worked out as described there, but starting from the second byte.
