type Point = {
  x: number
  y: number
}

function distance(a: Point, b: Point): number {
  return Math.hypot(b.x - a.x, b.y - a.y)
}

const origin = { x: 0, y: 0 }
const target = { x: 3, y: 4 }

console.log(distance(origin, target))
