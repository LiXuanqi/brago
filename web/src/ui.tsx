import { Pixel } from './Pixel'
import { X, Check, Bot } from 'lucide-react'
import { useEffect, useRef, type ReactNode } from 'react'
import type { Entry } from './model'

export function Brand() {
  return (
    <span className="brand">
      <Pixel name="bookmark" size={35} />
      Brago
    </span>
  )
}
export function Modal({
  title,
  children,
  close,
  wide = false,
}: {
  title: string
  children: ReactNode
  close: () => void
  wide?: boolean
}) {
  const ref = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const el = ref.current!
    el.showModal()
    return () => el.close()
  }, [])
  return (
    <dialog
      className={wide ? 'wide' : ''}
      ref={ref}
      aria-label={title}
      onCancel={(e) => {
        e.preventDefault()
        close()
      }}
    >
      <div className="dialog-title">
        <h2>{title}</h2>
        <button className="icon" aria-label="Close" onClick={close}>
          <X />
        </button>
      </div>
      {children}
    </dialog>
  )
}
export function Empty({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <div className="empty">
      <div className="well">
        <Pixel name="quill" size={32} />
      </div>
      <h2>{title}</h2>
      {children}
    </div>
  )
}
export function Mark({ e }: { e: Entry }) {
  return e.status === 'confirmed' && e.highlight ? (
    <Pixel name="star" size={18} />
  ) : e.status === 'unreviewed' ? (
    <Bot size={16} className="tint" />
  ) : (
    <Check size={15} className="tint" />
  )
}
export function Dot({ id }: { id: string }) {
  const color = ['#659cd5', '#8c7fca', '#e09960', '#d87874', '#82ae77', '#529f9e'][
    Array.from(id).reduce((v, c) => v + c.charCodeAt(0), 0) % 6
  ]
  return <span className="dot" style={{ background: color }} />
}
