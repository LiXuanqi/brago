import { Pixel } from './Pixel'
import { X, Check, Bot } from 'lucide-react'
import { useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react'
import type { Entry } from './model'

export function Brand() {
  return (
    <span className="brand">
      <Pixel name="bookmark" size={35} />
      Brago
    </span>
  )
}
export function useUnsavedChanges(dirty: boolean) {
  useEffect(() => {
    if (!dirty) return
    function warn(event: BeforeUnloadEvent) {
      event.preventDefault()
      event.returnValue = true
    }
    window.addEventListener('beforeunload', warn)
    return () => window.removeEventListener('beforeunload', warn)
  }, [dirty])
}

// Named fields are uncontrolled. The caller tracks changes to React-managed values.
export function useFormGuard(changed: boolean, close: () => void, message: string) {
  const [fieldsChanged, setFieldsChanged] = useState(false)
  const dirty = changed || fieldsChanged
  useUnsavedChanges(dirty)
  function onChange(event: FormEvent<HTMLFormElement>) {
    const form = event.currentTarget
    const target = event.target
    if (!(target instanceof HTMLInputElement) || target.form !== form || !target.name) return
    setFieldsChanged(
      Array.from(form.querySelectorAll<HTMLInputElement>('input[name]')).some(
        (input) => input.value !== input.defaultValue,
      ),
    )
  }
  function requestClose() {
    if (!dirty || confirm(message)) close()
  }
  return { onChange, requestClose }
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
    el.querySelector<HTMLElement>('[data-autofocus]')?.focus()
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
