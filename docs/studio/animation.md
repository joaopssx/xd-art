# Layers, frames and animation

## Layers panel

Each row has an eye (shown or hidden) and a lock, then the name; double click the name
to rename it. Rows can be dragged: a line shows where the layer will go, inside a group
when dropped on one. The background layer is marked (`sprite.md`).

- **Alt+click on the eye** shows that layer alone (and opens the groups around it so it
  can be seen); Alt+click again shows every layer.
- **Alt+click on the lock** locks every other image layer, so only that one can be drawn
  on; Alt+click again unlocks them all.

Both are one undo step. The panel draws every row; it stays quick for the few hundred
layers a sprite has, and is not virtualized.
