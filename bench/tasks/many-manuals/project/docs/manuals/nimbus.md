# Nimbus: owner's manual

Revision B1

The Nimbus is a battery-powered probe for temperature and humidity, meant for rooms, cellars and
small greenhouses. Most of them are sold to schools and museums, which is why the case has no
visible screws.

## Where to put it

Hang the unit at eye height, away from doors, radiators and direct sun. A wall that faces the
outside will read cold in winter.

## Power

The unit takes two AA cells. Lithium cells are advised below freezing. A fresh pair lasts between
two and four years, depending on how often it sends.

## Radio

A frame is sent every sixty seconds, and again at once when the temperature changes quickly.
Frames are not acknowledged, so a receiver should expect to miss a few.

## The frame

A frame is eleven bytes long. In this manual the first byte of a frame is byte 1. Numbers of two
bytes are sent with the least significant byte first.

Byte 1 is always 0x76, which tells our units from others on the same band.

The two bytes from byte 9 on hold the relative humidity as an unsigned 16-bit number, in tenths of
a percent. 0xFFFF in this field means that the humidity could not be measured.

Byte 2 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

Bytes 4 and 5 carry the last digits of the serial number, the same that is printed under the rear
cover.

Byte 8 holds the battery's voltage in tenths of a volt. When there is no battery voltage to
report, the field holds 0xFF.

Byte 3 is a set of flags for our service staff.

Bytes 6 and 7 hold the temperature as a signed 16-bit number, in hundredths of a degree Celsius.
When there is no temperature to report, the field holds 0x7FFF.

The last byte is a checksum: the sum of every byte before it plus 3, keeping only the lowest eight
bits.

## Care

Store spare units without their cells. The probe ages whether it is used or not, so replace it
after eight years.

## Warranty and disposal

At the end of its life this product must be taken to a collection point for electronic waste, not
thrown away with the rubbish.
