// Each row is one scanline of the sprite. A dot leaves the paper visible.
const ink = {
  K: '#301b15', B: '#75462d', b: '#bd8051', s: '#e5b77b',
  p: '#ffeac2', w: '#fff9e9', d: '#ebd3a8',
  g: '#e58a14', y: '#ffc62e', l: '#ffed82',
  R: '#790e1f', r: '#b4152e', h: '#e44848', H: '#ffac82',
  m: '#443334', c: '#897976', C: '#c9b9a6',
}

const folder = [
  '................',
  '................',
  '.KKKKKK.........',
  'KwwwwwvK........',
  'KpdddddvKKKKKKK.',
  'KpddddddddddddvK',
  'KKKKKKKKKKKKKKKK',
  'KuuuuuuuuuuuuutK',
  'KuaaaaaaaaaaaatK',
  'KuaaaaaaaaaaaatK',
  'KuaaaaaaaaaaaatK',
  'KtaaaaaaaaaaaatK',
  'KtttttttttttttvK',
  '.KKKKKKKKKKKKKK.',
  '................',
  '................',
]

const sprites = {
  hourglass: [
    '..KKKKKKKKKKKK..',
    '..KsssssssssBK..',
    '..KKKKKKKKKKKK..',
    '...KwwwwwwddK...',
    '...KplyyyggdK...',
    '....KpyyggdK....',
    '.....KpygdK.....',
    '......KygK......',
    '......KygK......',
    '.....KwydpK.....',
    '....KwwyppdK....',
    '...KwwlyggpdK...',
    '...KlyyyyyggK...',
    '..KKKKKKKKKKKK..',
    '..KbbbbbbbbbBK..',
    '..KKKKKKKKKKKK..',
  ],
  bookmark: [
    '..KKKKKKKKKKKK..',
    '..KhhhhhhhhhrK..',
    '..KhHhrrrrrrRK..',
    '..KhrrrrrrrrRK..',
    '..KhrrrrrrrrRK..',
    '..KhrrrrrrrrRK..',
    '..KrrrrrrrrrRK..',
    '..KrrrrrrrrrRK..',
    '..KrrrrrrrrrRK..',
    '..KrrrrrrrrrRK..',
    '..KrrrrRRrrrRK..',
    '..KrrrRKKRrrRK..',
    '..KrrRK..KRrRK..',
    '..KrRK....KRRK..',
    '..KRK......KRK..',
    '..KK........KK..',
  ],
  calendar: [
    '...KKK....KKK...',
    '...KCK....KCK...',
    '.KKKCKKKKKKCKKK.',
    'KhhKCKhhhhKCKhrK',
    'KrrKKrrrrrrKKrRK',
    'KrrrrrrrrrrrrrRK',
    'KRRRRRRRRRRRRRRK',
    'KwwwwwwwwwwwwwdK',
    'KwwwbbwwbbwwbbdK',
    'KwwwwwwwwwwwwwdK',
    'KwwwbbwwrrwwbbdK',
    'KwwwwwwwrrwwwwdK',
    'KwwwbbwwbbwwwwdK',
    'KdddddddddddddsK',
    '.KKKKKKKKKKKKKK.',
    '................',
  ],
  mail: [
    '................',
    '................',
    '.KKKKKKKKKKKKKK.',
    'KwwwwwwwwwwwwwpK',
    'KBwwwwwwwwwwwBpK',
    'KpBBwwwwwwwBBppK',
    'KpppBwwwwwBppppK',
    'KppppBBwBBpppppK',
    'KpppbddBdddbpppK',
    'KppbppppppppbppK',
    'KpbppppppppppbpK',
    'KbppppppppppppbK',
    'KdddddddddddddsK',
    '.KKKKKKKKKKKKKK.',
    '................',
    '................',
  ],
  star: [
    '.......KK.......',
    '......KllK......',
    '......KlyK......',
    '.....KlyygK.....',
    '.KKKKKlyygKKKKK.',
    'KllllllyyyyyyygK',
    'KlyyyyyyyyyyyggK',
    '.KgyyyyyyyyyggK.',
    '..KgyyyyyyyggK..',
    '...KyyyyyyygK...',
    '...KlyyyyyygK...',
    '..KlyyyggygggK..',
    '..KlyggKKggggK..',
    '..KygKK..KKggK..',
    '..KKK......KKK..',
    '................',
  ],
  report: [
    '....KKKKKKKKKKK.',
    '...KpwwwwwwwwwsK',
    '..KpsKKKKKKKKKsK',
    '..KpsKpppppppKsK',
    '..KpsKpBBBBppKK.',
    '..KpsKpppppppK..',
    '..KpsKpBBBBBpK..',
    '..KpsKpppppppK..',
    '..KpsKpBBBBppK..',
    '..KpsKpppppppK..',
    '.KKKKKKKKKKppK..',
    'KwwwwwwwwwsKpK..',
    'KpsssssssssKpK..',
    'KbbbbbbbbbbKsK..',
    '.KKKKKKKKKKKK...',
    '................',
  ],
  quill: [
    '...........KKKKK',
    '.........KKlllyK',
    '........KlllyygK',
    '.......KlwlyggK.',
    '......KlwlygKK..',
    '.....KlwlyBKK...',
    '....KlwlyByggK..',
    '....KplyByggK...',
    '...KplyBygKK....',
    '...KpyByKK......',
    '...KyBygK.......',
    '..KsBKKK........',
    '..KBK...........',
    '.KBK............',
    '.KK.............',
    'K...............',
  ],
  avatar: [
    '.....KKKKKK.....',
    '...KKmmccmmKK...',
    '..KmmccmmmmmmK..',
    '.KmmcmmmmKKmmK..',
    '.KmmmmmKKssKmKK.',
    '.KmmmKKspppsKmK.',
    '.KmmKsppppppsmK.',
    '.KKmKpKppppKpKK.',
    '.KsKKpKppppKpK..',
    '.KspKHHppppHHK..',
    '..KKspppBBppsK..',
    '....KssppppsK...',
    '...KKbKsssKKK...',
    '..KuuaKsbpKaaK..',
    '.KuatuaKKKaatuK.',
    '.KaaKtaaaaatKaK.',
  ],
  gear: [
    '......KKKK......',
    '......KCCK......',
    '..KK..KwcK..KK..',
    '.KCwKKKCCKKKwCK.',
    '..KCCCCccCCCCK..',
    '...KCCKmmKCCK...',
    'KKKCCK....KCCKKK',
    'KwwCcK....KccCcK',
    'KCCccK....KccCcK',
    'KKKcCcKmmKccmKKK',
    '...KCCCCccccK...',
    '..KCCCcccccmmK..',
    '.KccKKKccKKKcmK.',
    '..KK..KcmK..KK..',
    '......KmmK......',
    '......KKKK......',
  ],
  folder,
  folderBlue: folder,
  folderPurple: folder,
}
type Name = keyof typeof sprites

function paths(name: Name) {
  const accent = name === 'folderBlue'
    ? ['#b7ddf5', '#689ed0', '#4075aa', '#30486a']
    : name === 'folderPurple'
      ? ['#e0bdf1', '#ac82d6', '#80539e', '#493460']
      : ['#c7dd92', '#92b065', '#6b8c45', '#416039']
  const [u, a, t, v] = accent
  const colors: Record<string, string> = { ...ink, u, a, t, v }
  const layers: Record<string, string> = {}
  sprites[name].forEach((row, y) => {
    for (const match of row.matchAll(/([^.])\1*/g)) {
      const color = colors[match[1]]
      const length = match[0].length
      layers[color] = (layers[color] ?? '') + `M${match.index} ${y}h${length}v1h-${length}Z`
    }
  })
  return Object.entries(layers).map(([fill, d]) => <path key={fill} fill={fill} d={d} />)
}

const artwork = Object.fromEntries((Object.keys(sprites) as Name[]).map((name) => [name, paths(name)]))

export function Pixel({ name, size = 22 }: { name: Name; size?: number }) {
  return (
    <svg
      className="pixel"
      width={size}
      height={size}
      aria-hidden="true"
      viewBox="0 0 16 16"
      shapeRendering="crispEdges"
    >
      {artwork[name]}
    </svg>
  )
}
