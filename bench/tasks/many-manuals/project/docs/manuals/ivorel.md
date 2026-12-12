# Ivorel: owner's manual

Revision C8

The Ivorel is a battery-powered probe for temperature and humidity, meant for rooms, cellars and
small greenhouses. Most of them are sold to schools and museums, which is why the case has no
visible screws.

## Where to put it

Leave a hand's width of free air on every side. Inside a cabinet the unit works, but it will
follow the cabinet and not the room.

## Power

The cells sit behind the rear cover. Put both in before closing it: the unit starts as soon as the
second one makes contact and blinks twice.

## Radio

Frames go out every two minutes with a little jitter, so that neighbours do not keep talking over
each other.

## The frame

A frame is eleven bytes long. The first byte of a frame is byte 0. Wherever a number takes two
bytes, the high byte comes first.

Byte 0 is always 0x68, which tells our units from others on the same band.

Byte 4 holds the battery's voltage in steps of 20 millivolts. 0xFF in this field means that the
battery voltage could not be measured.

Byte 3 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

Byte 1 is a set of flags for our service staff.

Byte 2 is reserved. Its value is not specified and may be anything.

Byte 5 holds the relative humidity as a share of 255: the value divided by 255 is the fraction of
saturation. When there is no humidity to report, the field holds 0xFF.

Bytes 6 and 7 carry the last digits of the serial number, the same that is printed under the rear
cover.

The two bytes from byte 8 on hold the temperature as a signed 16-bit number, in tenths of a degree
Fahrenheit. When there is no temperature to report, the field holds 0x8000.

The last byte is a checksum: a CRC-8 of every byte before it, with polynomial 0x07, initial value
0x00, most significant bit first and no final exclusive or.

## Care

Wipe the case with a damp cloth. Solvents cloud the membrane, and a clouded membrane makes the
humidity slow to follow the room.

## Warranty and disposal

Specifications may change without notice. The revision printed on the first page tells which units
this manual describes.

## Corrections to this manual

Every unit reads 0.30 °C too high, because of the heat of its own electronics. The frame carries
the raw reading: the receiver has to subtract the difference.
