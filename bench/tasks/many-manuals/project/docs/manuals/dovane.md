# Dovane: owner's manual

Revision E4

The Dovane reports the temperature and the humidity of the place it hangs in, and the state of its
own battery. It was designed for cold stores, where a probe is expected to work for years without
being touched.

## Where to put it

Fix the bracket with the two screws supplied and slide the unit down until it clicks. Do not seal
the slots at the bottom: air has to reach the probe.

## Power

The cells sit behind the rear cover. Put both in before closing it: the unit starts as soon as the
second one makes contact and blinks twice.

## Radio

A frame is sent every sixty seconds, and again at once when the temperature changes quickly.
Frames are not acknowledged, so a receiver should expect to miss a few.

## The frame

A frame is eleven bytes long. The first byte of a frame is byte 0. Numbers of two bytes are sent
with the least significant byte first.

Byte 0 is always 0xB7, which tells our units from others on the same band.

Byte 1 holds the relative humidity as a whole percentage. When there is no humidity to report, the
field holds 0xFF.

Byte 6 is a set of flags for our service staff.

Byte 2 holds the battery's voltage in tenths of a volt. When there is no battery voltage to
report, the field holds 0xFF.

Byte 9 is reserved. Its value is not specified and may be anything.

The two bytes from byte 7 on hold the temperature as a signed 16-bit number, in hundredths of a
degree Celsius. When there is no temperature to report, the field holds 0x8000.

Byte 3 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

Bytes 4 and 5 carry the last digits of the serial number, the same that is printed under the rear
cover.

The last byte is a checksum: the sum of every byte before it plus 199, keeping only the lowest
eight bits.

## Care

Wipe the case with a damp cloth. Solvents cloud the membrane, and a clouded membrane makes the
humidity slow to follow the room.

## Warranty and disposal

The warranty covers two years from the date of purchase. It does not cover units that were
painted, drilled or dropped in water.

## Corrections to this manual

Every unit reads 0.30 °C too high, because of the heat of its own electronics. The frame carries
the raw reading: the receiver has to subtract the difference.
