# Wyndham: owner's manual

Revision E7

The Wyndham is a battery-powered probe for temperature and humidity, meant for rooms, cellars and
small greenhouses. It replaces an earlier model of the same shape; the two can be told apart by
the colour of the rear cover.

## Where to put it

Leave a hand's width of free air on every side. Inside a cabinet the unit works, but it will
follow the cabinet and not the room.

## Power

The unit takes two AA cells. Lithium cells are advised below freezing. A fresh pair lasts between
two and four years, depending on how often it sends.

## Radio

In open air the signal reaches some two hundred metres. Indoors, count on two walls. If frames are
lost, turn the unit a quarter turn before moving it.

## The frame

A frame is nine bytes long. In this manual the first byte of a frame is byte 1. Wherever a number
takes two bytes, the high byte comes first.

Byte 1 is always 0x5F, which tells our units from others on the same band.

Byte 3 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

The two bytes from byte 5 on carry the last digits of the serial number, the same that is printed
under the rear cover.

Byte 2 holds the battery's voltage in tenths of a volt. When there is no battery voltage to
report, the field holds 0x00.

Byte 8 holds the temperature in half degrees Celsius, counted up from -40 °C, so that 0 stands for
-40 °C and 80 for 0 °C. When there is no temperature to report, the field holds 0xFF.

Byte 4 holds the relative humidity as a share of 255: the value divided by 255 is the fraction of
saturation. 0xFF in this field means that the humidity could not be measured.

Byte 7 is a set of flags for our service staff.

The last byte is a checksum: the sum of every byte before it plus 87, keeping only the lowest
eight bits.

## Care

Wipe the case with a damp cloth. Solvents cloud the membrane, and a clouded membrane makes the
humidity slow to follow the room.

## Warranty and disposal

At the end of its life this product must be taken to a collection point for electronic waste, not
thrown away with the rubbish.

## Corrections to this manual

One of the service flags does matter to a receiver. When bit 3 of the flags is set (bit 0 being
the least significant), the humidity probe has failed and the humidity in that frame must be taken
as missing, whatever its field says.
