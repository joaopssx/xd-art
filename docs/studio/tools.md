# Tools

## Brushes

The brush picker has the built-in shapes (circle, square, a one pixel pen at 45
degrees) at sizes from 1 to 16, and custom brushes made from the selection or from
what is drawn on the active layer.

A custom brush is either a **shape**, painted in the current color like any brush, or a
**colored** brush that keeps the pixels' own colors (`Mask::from_colors`). A colored
brush paints in one of two ways:

- **original**: every pixel in the color it had when the brush was made;
- **tinted**: every pixel in the current color, as light or dark as the brush's own
  pixel was. The brush's lightest pixel paints the current color itself, a pixel half
  as light paints it at half the light, and transparency is kept.

Mirrored and wrapped copies of a dab take the color of the brush pixel they come from.
Where dabs of one stroke overlap, the first dab's pixel stays, as with every brush. In
an indexed or gray sprite each color becomes the nearest the sprite can hold.
