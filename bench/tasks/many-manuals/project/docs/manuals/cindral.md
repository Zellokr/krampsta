# Cindral: owner's manual

Revision C5

The Cindral is a battery-powered probe for temperature and humidity, meant for rooms, cellars and
small greenhouses. Up to forty of them can share one receiver as long as they are not all switched
on in the same second.

## Where to put it

Stand it on any flat surface or hang it from the eyelet. Give it half an hour to settle before
trusting what it says.

## Power

A single CR123 cell powers the unit. Change it when the receiver warns of it; nothing is lost,
because the unit keeps no history.

## Radio

The unit sends on the 868 MHz band and never listens. Walls of reinforced concrete halve the
range, and a metal door can end it.

## The frame

A frame is ten bytes long. The first byte of a frame is byte 0. Wherever a number takes two bytes,
the high byte comes first.

Byte 0 is always 0x62, which tells our units from others on the same band.

Byte 3 holds the battery's voltage in tenths of a volt. When there is no battery voltage to
report, the field holds 0x00.

The two bytes from byte 7 on carry the last digits of the serial number, the same that is printed
under the rear cover.

Byte 1 holds the relative humidity as a whole percentage. 0xFF in this field means that the
humidity could not be measured.

Byte 5 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

Byte 4 holds the temperature in half degrees Celsius, counted up from -40 °C, so that 0 stands for
-40 °C and 80 for 0 °C. When there is no temperature to report, the field holds 0xFF.

Byte 6 is reserved. Its value is not specified and may be anything.

Byte 2 is a set of flags for our service staff.

The last byte is a checksum: the sum of every byte before it plus 128, keeping only the lowest
eight bits.

## Care

If the humidity seems stuck, leave the unit for a day in a dry room. Condensation on the probe
goes away by itself.

## Warranty and disposal

At the end of its life this product must be taken to a collection point for electronic waste, not
thrown away with the rubbish.

## Corrections to this manual

The checksum does not cover the first byte of the frame, whatever the section about the frame
says: it is worked out as described there, but starting from the second byte.
