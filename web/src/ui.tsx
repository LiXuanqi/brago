import { X, Feather, Check, Star, Bot } from 'lucide-react'
import { useEffect, useRef, type ReactNode } from 'react'
import type { Entry } from './model'

export function Brand() {
  return (
    <span className="brand">
      <svg width="27" height="28" viewBox="0 0 28 28" aria-hidden="true" fill="none">
        <rect width="28" height="28" rx="8" fill="#176751" />
        <path d="M7 5h4v9l6-6a3 3 0 0 1 4 4l-9 9H7z" fill="white" />
        <circle cx="19.5" cy="19.5" r="3" fill="#abdcb1" />
      </svg>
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
        <Feather size={26} />
      </div>
      <h2>{title}</h2>
      {children}
    </div>
  )
}
export function Mark({ e }: { e: Entry }) {
  return e.status === 'confirmed' && e.highlight ? (
    <Star size={16} className="star" fill="currentColor" />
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
