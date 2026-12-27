import { useEffect, useRef } from 'react'

const width = 240
const height = 64

// All coordinates are artwork pixels. Keep the meadow identical on redraws.
function paint(ctx: CanvasRenderingContext2D, pending: boolean) {
  ctx.clearRect(0, 0, width, height)
  let seed = 173
  function random(n: number) {
    seed = (seed * 16807) % 2147483647
    return Math.floor((seed / 2147483647) * n)
  }
  function dot(x: number, y: number, color: string, w = 1, h = 1) {
    ctx.fillStyle = color
    ctx.fillRect(x, y, w, h)
  }
  function sprite(x: number, y: number, palette: Record<string, string>, rows: string[]) {
    rows.forEach((row, j) => {
      for (let i = 0; i < row.length; i++) {
        if (palette[row[i]]) dot(x + i, y + j, palette[row[i]])
      }
    })
  }
  function line(color: string, points: number[], thickness = 1) {
    for (let i = 2; i < points.length; i += 2) {
      const [x, y, u, v] = points.slice(i - 2, i + 2)
      const steps = Math.max(Math.abs(u - x), Math.abs(v - y))
      for (let j = 0; j <= steps; j++) {
        const t = j / steps
        dot(Math.round(x + t * (u - x)), Math.round(y + t * (v - y)), color, thickness, thickness)
      }
    }
  }

  const cloud = [
    '        ooooo',
    '      oo.....o',
    '  oooo.......sooo',
    ' o.......sssss...o',
    'o...sssssssssssssso',
    'ooooooooooooooooooo',
  ]
  const sky = { o: '#b59e7b', s: '#efdbbb', '.': '#fffef2' }
  sprite(44, 17, sky, cloud)
  sprite(69, 7, sky, cloud)

  // Layer distant ridges behind the foothills.
  function ridge(color: string, points: number[], floor: number) {
    for (let i = 2; i < points.length; i += 2) {
      const [x, y, u, v] = points.slice(i - 2, i + 2)
      for (let j = x; j < u; j++) {
        const top = Math.round(y + ((j - x) * (v - y)) / (u - x)) + random(2)
        dot(j, top, color, 1, floor - top)
      }
    }
  }
  ridge('#b5c5c3', [5, 50, 25, 41, 30, 42, 46, 34, 51, 34, 74, 48], 51)
  ridge('#8aa4ad', [27, 50, 49, 39, 56, 38, 77, 28, 82, 28, 95, 35, 102, 34, 129, 47], 51)
  ridge('#74919e', [66, 45, 83, 31, 92, 35, 97, 38, 103, 36, 111, 39, 115, 39, 131, 47], 51)
  line('#c3cfc7', [47, 42, 54, 39, 61, 38, 75, 31, 82, 31, 88, 34], 2)
  line('#fffef8', [64, 35, 76, 28, 82, 28, 89, 32], 2)
  line('#fffef8', [70, 32, 75, 30, 79, 31, 82, 29, 84, 32, 87, 31, 91, 34])
  line('#d9daca', [78, 31, 70, 37, 66, 38])
  line('#c1cecb', [81, 33, 78, 37])
  ridge('#9daea0', [17, 50, 38, 44, 47, 46, 62, 41, 69, 42, 79, 38, 87, 40, 92, 39, 110, 46], 52)
  ridge(
    '#6c8a75',
    [
      25, 51, 60, 47, 74, 43, 77, 44, 85, 41, 97, 44, 105, 41, 110, 42, 115, 40, 125, 44, 133, 41, 151,
      48,
    ],
    52,
  )

  // Grassy knoll, with a broken edge that dissolves into the paper.
  const grass = ['#626b33', '#84883a', '#a09d47', '#bbb152', '#d7c56a', '#eee299']
  for (let x = 3; x < 237; x++) {
    const taper = Math.max(0, x - 221)
    const top =
      Math.round(49 + taper * 0.55 - 13 * (x / width) ** 2 + 1.4 * Math.sin(x / 12)) + random(3)
    const bottom = Math.round(53 - taper * 0.45 + 8 * Math.sin((Math.PI * (x - 3)) / 235)) + random(3)
    for (let y = top; y < bottom; y++) {
      const shade = Math.sin(x / 13 + y / 3) + Math.cos(x / 8 + y / 2)
      const tint = Math.round(2 + shade / 2 + (random(3) - 1) * 0.72)
      dot(x, y, grass[tint])
    }
    if (random(3) === 0) dot(x, top - 1, grass[random(4)])
    if (random(2)) dot(x, bottom, grass[4 + random(2)], 2)
  }
  for (let i = 0; i < 132; i++) {
    const x = 19 + random(207)
    const y = Math.round(51 + Math.sin(x / 16) * 1.3 + random(5) - (x * x) / 4500)
    const flower = random(3) ? '#fffef6' : '#feca4d'
    dot(x, y, '#717635', 1, 2)
    dot(x, y - 1, flower, 1 + random(2))
    if (random(4) === 0) dot(x, y - 2, '#fffbea', 2)
  }

  // Windswept tree. Draw the branches before their clumps of leaves.
  const bark = '#553729'
  const grain = '#996338'
  line('#686532', [176, 47, 198, 42, 220, 42], 2)
  line(bark, [184, 46, 195, 41, 198, 33, 190, 24, 177, 20, 160, 22], 4)
  line(bark, [196, 40, 202, 33, 201, 24, 197, 14, 183, 8], 3)
  line(bark, [200, 31, 208, 23, 225, 19], 2)
  line(bark, [204, 28, 214, 25, 218, 21], 2)
  line(bark, [197, 37, 195, 32, 180, 25, 165, 26, 142, 20], 2)
  line(bark, [172, 23, 165, 17, 167, 13], 2)
  line(bark, [198, 24, 187, 18, 184, 9], 2)
  line(bark, [200, 21, 209, 16, 212, 11])
  line(bark, [199, 39, 200, 43, 207, 44], 2)
  line(grain, [185, 46, 196, 41, 199, 33, 191, 24, 177, 21, 164, 22], 2)
  line(grain, [200, 34, 202, 27, 198, 16, 193, 13])
  line(grain, [200, 41, 205, 44])
  line('#d09153', [196, 40, 199, 35])
  line('#d09153', [193, 28, 190, 25, 179, 22])
  const leaves = ['#344529', '#46532c', '#59692f', '#7c8536', '#969d3f', '#b9b454']
  function foliage(cx: number, cy: number, rx: number, ry: number) {
    for (let y = -ry; y <= ry; y++) {
      for (let x = -rx; x <= rx; x++) {
        if ((x / rx) ** 2 + (y / ry) ** 2 > 0.84 + random(40) / 100) continue
        const light = 2 - (y / ry) * 1.6 - (x / rx) * 0.7 + random(3) - 1
        dot(cx + x, cy + y, leaves[Math.min(5, Math.max(0, Math.round(light)))], 1 + random(2))
      }
    }
  }
  for (const [x, y, w, h] of [
    [137, 21, 13, 4],
    [149, 19, 12, 5],
    [141, 17, 8, 4],
    [157, 19, 7, 3],
    [130, 22, 7, 3],
    [163, 14, 10, 4],
    [171, 12, 9, 5],
    [165, 11, 6, 4],
    [156, 15, 6, 3],
    [187, 10, 14, 5],
    [196, 8, 11, 5],
    [179, 8, 10, 4],
    [186, 6, 10, 4],
    [200, 9, 7, 3],
    [221, 17, 12, 5],
    [211, 16, 9, 4],
    [219, 14, 9, 4],
    [230, 18, 6, 3],
  ])
    foliage(x, y, w, h)

  dot(129, 55, '#747128', 25, 2)
  sprite(133, 36, { '#': '#261c1c', '+': '#503830', '*': '#805235' }, [
    ' #      #',
    ' ##    ##',
    ' ########',
    ' ########',
    '+#########',
    ' ########',
    '  ######',
    '  *+++++',
    '  #######',
    '  ########',
    '  #########',
    ' ##########      ##',
    ' ##########       ##',
    '+##########        ##',
    '+###########       ##',
    '+###########       ##',
    ' ###########      ##',
    ' ###########    ####',
    '  #################',
    '   ##############',
  ])

  dot(161, 56, '#79752f', 12)
  sprite(
    160,
    29,
    {
      '#': '#4c2021',
      '+': '#92122b',
      r: '#ca2636',
      h: '#ff7763',
      w: '#fff3cb',
      s: '#5b2526',
      b: '#a43529',
    },
    [
      '   ##########',
      '  #hrrrrrrrr+#',
      ' #hrrrrrrrrrr+#',
      '#hrrrrrrrrrrr++#',
      '################',
      '#hrrrrrrrrrrr++#',
      '#hrrrrrrrrrrr++#',
      '#hrrwwwwwwwww++#',
      '#hrrrrrrrrrrr++#',
      '#hrrwwwwwwwww++#',
      '#hrrrrrwwrrrr++#',
      '#hrrrrrwwrrrr++#',
      '#hrrrrrrrrrrr++#',
      '#++++++++++++++#',
      ' ##############',
      '      ssss',
      '      ssss',
      '      sbbs',
      '      sbbs',
      '      sbbs',
      '      sbbs',
      '      sbbs',
      '      sbbs',
      '      sbbs',
      '      sbbs',
      '      sbbs',
      '      ssss',
    ],
  )
  if (pending) {
    sprite(162, 25, { '#': bark, '.': '#fff9db', '+': '#d49860' }, [
      '############',
      '#+........+#',
      '#.++....++.#',
      '#...++++...#',
      '#....++....#',
      '#..........#',
      '#..........#',
      '############',
    ])
  }
}

export function Landscape({ pending }: { pending: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  useEffect(() => {
    const context = canvas.current?.getContext('2d')
    if (context) paint(context, pending)
  }, [pending])
  return (
    <canvas
      aria-hidden="true"
      ref={canvas}
      width={width}
      height={height}
      style={{ display: 'block', width: '100%', height: 'auto', imageRendering: 'pixelated' }}
    />
  )
}
