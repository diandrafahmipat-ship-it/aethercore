import type { ButtonHTMLAttributes, ReactNode } from 'react';

type ButtonVariant = 'primary' | 'secondary' | 'ghost' | 'danger' | 'emerald' | 'amber';
type ButtonSize = 'xs' | 'sm' | 'md';

interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
  icon?: ReactNode;
}

const VARIANT_CLASSES: Record<ButtonVariant, string> = {
  primary:
    'bg-[#F3F4F6] text-[#0C0D10] hover:bg-white border border-transparent font-medium',
  emerald:
    'bg-emerald-500/15 text-emerald-400 hover:bg-emerald-500/25 border border-emerald-500/25 font-medium',
  amber:
    'bg-amber-500/15 text-amber-300 hover:bg-amber-500/25 border border-amber-500/25 font-medium',
  secondary:
    'bg-[#1B1E25] text-[#E5E7EB] hover:bg-[#232730] border border-white/[0.08] font-medium',
  ghost:
    'bg-transparent text-[#9CA3AF] hover:text-[#F3F4F6] hover:bg-white/[0.05] border border-transparent',
  danger:
    'bg-rose-500/12 text-rose-400 hover:bg-rose-500/22 border border-rose-500/25 font-medium',
};

const SIZE_CLASSES: Record<ButtonSize, string> = {
  xs: 'h-7 px-2.5 text-xs gap-1.5 rounded-md',
  sm: 'h-8 px-3 text-xs gap-1.5 rounded-lg',
  md: 'h-9 px-3.5 text-[13px] gap-2 rounded-lg',
};

export function Button({
  variant = 'secondary',
  size = 'sm',
  icon,
  className = '',
  disabled,
  children,
  ...rest
}: ButtonProps) {
  return (
    <button
      disabled={disabled}
      className={`inline-flex items-center justify-center transition-colors duration-150 cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed select-none ${VARIANT_CLASSES[variant]} ${SIZE_CLASSES[size]} ${className}`}
      {...rest}
    >
      {icon && <span className="shrink-0">{icon}</span>}
      {children}
    </button>
  );
}
