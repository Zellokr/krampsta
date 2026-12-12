# Elmsund: owner's manual

Revision B3

The Elmsund is a battery-powered probe for temperature and humidity, meant for rooms, cellars and
small greenhouses. It was designed for cold stores, where a probe is expected to work for years
without being touched.

## Where to put it

Hang the unit at eye height, away from doors, radiators and direct sun. A wall that faces the
outside will read cold in winter.

## Power

A single CR123 cell powers the unit. Change it when the receiver warns of it; nothing is lost,
because the unit keeps no history.

## Radio

A frame is sent every sixty seconds, and again at once when the temperature changes quickly.
Frames are not acknowledged, so a receiver should expect to miss a few.

## The frame

A frame is nine bytes long. In this manual the first byte of a frame is byte 1. Wherever a number
takes two bytes, the low byte comes first.

Byte 1 is always 0x9A, which tells our units from others on the same band.

The two bytes from byte 4 on carry the last digits of the serial number, the same that is printed
under the rear cover.

Byte 7 holds the battery's voltage in tenths of a volt. 0xFF in this field means that the battery
voltage could not be measured.

Byte 8 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

Byte 6 holds the temperature in half degrees Celsius, counted up from -40 °C, so that 0 stands for
-40 °C and 80 for 0 °C. When there is no temperature to report, the field holds 0xFE.

Byte 3 is a set of flags for our service staff.

Byte 2 holds the relative humidity as a share of 255: the value divided by 255 is the fraction of
saturation. When there is no humidity to report, the field holds 0xFF.

The last byte is a checksum: the sum of every byte before it, keeping only the lowest eight bits.

## Care

If the humidity seems stuck, leave the unit for a day in a dry room. Condensation on the probe
goes away by itself.

## Warranty and disposal

At the end of its life this product must be taken to a collection point for electronic waste, not
thrown away with the rubbish.

## Corrections to this manual

One of the service flags does matter to a receiver. When bit 7 of the flags is set (bit 0 being
the least significant), the humidity probe has failed and the humidity in that frame must be taken
as missing, whatever its field says.
