# Borrel: owner's manual

Revision E1

The Borrel reports the temperature and the humidity of the place it hangs in, and the state of its
own battery. Up to forty of them can share one receiver as long as they are not all switched on in
the same second.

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

A frame is eleven bytes long. The first byte of a frame is byte 0. Wherever a number takes two
bytes, the high byte comes first.

Byte 0 is always 0x15, which tells our units from others on the same band.

Bytes 4 and 5 hold the battery's voltage as an unsigned 16-bit number, in millivolts. When there
is no battery voltage to report, the field holds 0xFFFF.

Byte 1 is a set of flags for our service staff.

Byte 8 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

The two bytes from byte 2 on hold the temperature as a signed 16-bit number, in tenths of a degree
Fahrenheit. When there is no temperature to report, the field holds 0x8000.

Bytes 6 and 7 carry the last digits of the serial number, the same that is printed under the rear
cover.

Byte 9 holds the relative humidity as a share of 255: the value divided by 255 is the fraction of
saturation. 0xFF in this field means that the humidity could not be measured.

The last byte is a checksum: the exclusive or of every byte before it.

## Care

Wipe the case with a damp cloth. Solvents cloud the membrane, and a clouded membrane makes the
humidity slow to follow the room.

## Warranty and disposal

At the end of its life this product must be taken to a collection point for electronic waste, not
thrown away with the rubbish.

## Corrections to this manual

The manual says that a missing humidity is sent as 0xFF. The units send 0xFE instead, and have
done so since the first batch. 0xFF has no special meaning.
