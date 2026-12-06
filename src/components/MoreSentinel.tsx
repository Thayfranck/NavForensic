import { useEffect, useRef } from "react";

/** Charge la suite d'une galerie quand ce repère devient visible (ou au clic). */
export function MoreSentinel({ onMore, left }: { onMore: () => void; left: number }) {
  const ref = useRef<HTMLButtonElement>(null);
  const cb = useRef(onMore);
  cb.current = onMore;
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const io = new IntersectionObserver((es) => es.some((e) => e.isIntersecting) && cb.current());
    io.observe(el);
    return () => io.disconnect();
  }, [left]);
  return (
    <button ref={ref} className="btn moresentinel" onClick={onMore}>
      Afficher la suite ({left} restante{left > 1 ? "s" : ""})
    </button>
  );
}
