# Zephyrin: owner's manual

Revision C6

Thank you for choosing the Zephyrin. It measures temperature and humidity and sends both by radio
to a receiver. It was designed for cold stores, where a probe is expected to work for years
without being touched.

## Where to put it

Fix the bracket with the two screws supplied and slide the unit down until it clicks. Do not seal
the slots at the bottom: air has to reach the probe.

## Power

The cells sit behind the rear cover. Put both in before closing it: the unit starts as soon as the
second one makes contact and blinks twice.

## Radio

Frames go out every two minutes with a little jitter, so that neighbours do not keep talking over
each other.

## The frame

A frame is ten bytes long. The first byte of a frame is byte 0. Numbers of two bytes are sent with
the most significant byte first.

Byte 0 is always 0x2F, which tells our units from others on the same band.

Byte 8 holds the battery's voltage in tenths of a volt. 0xFF in this field means that the battery
voltage could not be measured.

Byte 4 holds the relative humidity as a whole percentage. 0xFF in this field means that the
humidity could not be measured.

Byte 5 is a set of flags for our service staff.

Byte 6 holds the temperature in half degrees Celsius, counted up from -40 °C, so that 0 stands for
-40 °C and 80 for 0 °C. When there is no temperature to report, the field holds 0xFE.

Byte 1 is reserved. Its value is not specified and may be anything.

Byte 7 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

The two bytes from byte 2 on carry the last digits of the serial number, the same that is printed
under the rear cover.

The last byte is a checksum: a CRC-8 of every byte before it, with polynomial 0x07, initial value
0x00, most significant bit first and no final exclusive or.

## Care

Wipe the case with a damp cloth. Solvents cloud the membrane, and a clouded membrane makes the
humidity slow to follow the room.

## Warranty and disposal

The warranty covers two years from the date of purchase. It does not cover units that were
painted, drilled or dropped in water.
