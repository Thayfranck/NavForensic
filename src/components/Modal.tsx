import { useEffect, useRef, type ReactNode } from "react";

// Pile des fenêtres ouvertes : Échap ne ferme que celle du dessus.
const stack: number[] = [];
let seq = 0;

/** Nombre de fenêtres modales ouvertes (les raccourcis globaux s'effacent alors). */
export const modalOpen = () => stack.length > 0;

/**
 * Fenêtre modale. Un clic à côté ne la ferme pas (pas de saisie perdue) :
 * Échap ou un bouton. `confirmClose` peut refuser la fermeture par Échap.
 */
export function Modal({
  onClose,
  wide,
  confirmClose,
  children,
  label,
}: {
  onClose: () => void;
  wide?: boolean;
  confirmClose?: () => Promise<boolean> | boolean;
  children: ReactNode;
  label?: string;
}) {
  const latest = useRef({ onClose, confirmClose });
  latest.current = { onClose, confirmClose };
  useEffect(() => {
    const id = ++seq;
    stack.push(id);
    const onKey = async (e: KeyboardEvent) => {
      if (e.key !== "Escape" || stack[stack.length - 1] !== id) return;
      e.preventDefault();
      e.stopPropagation();
      const c = latest.current.confirmClose;
      if (!c || (await c())) latest.current.onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
      stack.splice(stack.indexOf(id), 1);
    };
  }, []);
  return (
    <div className="overlay">
      <div className={"modal" + (wide ? " wide" : "")} role="dialog" aria-modal="true" aria-label={label}>
        {children}
      </div>
    </div>
  );
}
