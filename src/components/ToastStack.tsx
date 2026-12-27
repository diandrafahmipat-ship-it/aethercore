import { AlertTriangle, CheckCircle2, Info, X, XCircle } from 'lucide-react';
import { AnimatePresence, motion } from 'framer-motion';
import { useStudioStore } from '../stores/useStudioStore';

export function ToastStack() {
  const toasts = useStudioStore((s) => s.toasts);
  const dismiss = useStudioStore((s) => s.dismissToast);

  return (
    <div className="fixed bottom-4 right-4 z-50 flex flex-col gap-2 w-80 pointer-events-none">
      <AnimatePresence>
        {toasts.map((toast) => {
          const icon =
            toast.tone === 'success' ? (
              <CheckCircle2 className="h-4 w-4 text-emerald-400 shrink-0 mt-0.5" />
            ) : toast.tone === 'warning' ? (
              <AlertTriangle className="h-4 w-4 text-amber-400 shrink-0 mt-0.5" />
            ) : toast.tone === 'error' ? (
              <XCircle className="h-4 w-4 text-rose-400 shrink-0 mt-0.5" />
            ) : (
              <Info className="h-4 w-4 text-zinc-400 shrink-0 mt-0.5" />
            );

          return (
            <motion.div
              key={toast.id}
              initial={{ opacity: 0, y: 10, scale: 0.98 }}
              animate={{ opacity: 1, y: 0, scale: 1 }}
              exit={{ opacity: 0, y: 6, scale: 0.98 }}
              transition={{ duration: 0.16 }}
              className="pointer-events-auto bg-[#181B22] border border-white/10 rounded-lg px-3.5 py-2.5 shadow-2xl flex items-start gap-2.5"
            >
              {icon}
              <div className="min-w-0 flex-1">
                <div className="text-xs font-medium text-[#F3F4F6]">{toast.title}</div>
                {toast.detail && (
                  <div className="text-[11px] text-[#9CA3AF] mt-0.5 break-words">
                    {toast.detail}
                  </div>
                )}
              </div>
              <button
                type="button"
                onClick={() => dismiss(toast.id)}
                className="text-zinc-500 hover:text-zinc-200 transition-colors"
                aria-label="Dismiss notification"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            </motion.div>
          );
        })}
      </AnimatePresence>
    </div>
  );
}
