# Yarrow: owner's manual

Revision D1

The Yarrow is a battery-powered probe for temperature and humidity, meant for rooms, cellars and
small greenhouses. Up to forty of them can share one receiver as long as they are not all switched
on in the same second.

## Where to put it

Stand it on any flat surface or hang it from the eyelet. Give it half an hour to settle before
trusting what it says.

## Power

The unit takes two AA cells. Lithium cells are advised below freezing. A fresh pair lasts between
two and four years, depending on how often it sends.

## Radio

The unit sends on the 868 MHz band and never listens. Walls of reinforced concrete halve the
range, and a metal door can end it.

## The frame

A frame is ten bytes long. The first byte of a frame is byte 0. Wherever a number takes two bytes,
the high byte comes first.

Byte 0 is always 0x20, which tells our units from others on the same band.

Byte 3 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

The two bytes from byte 5 on hold the battery's voltage as an unsigned 16-bit number, in
millivolts. When there is no battery voltage to report, the field holds 0xFFFF.

Byte 2 is reserved. Its value is not specified and may be anything.

Byte 1 is a set of flags for our service staff.

Byte 4 holds the relative humidity as a share of 255: the value divided by 255 is the fraction of
saturation. When there is no humidity to report, the field holds 0xFF.

The two bytes from byte 7 on hold the temperature as a signed 16-bit number, in tenths of a degree
Fahrenheit. 0x8000 in this field means that the temperature could not be measured.

The last byte is a checksum: the sum of every byte before it plus 169, keeping only the lowest
eight bits.

## Care

Store spare units without their cells. The probe ages whether it is used or not, so replace it
after eight years.

## Warranty and disposal

At the end of its life this product must be taken to a collection point for electronic waste, not
thrown away with the rubbish.

## Corrections to this manual

The checksum does not cover the first byte of the frame, whatever the section about the frame
says: it is worked out as described there, but starting from the second byte.
