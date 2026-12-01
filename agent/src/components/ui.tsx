import type { ReactNode } from "react";

export function Card({ children, className = "" }: { children: ReactNode; className?: string }) {
  return (
    <div className={`rounded-xl border border-[#1a2330] bg-[#0f151e] ${className}`}>{children}</div>
  );
}

export function SectionHeading({
  title,
  hint,
  badge,
}: {
  title: string;
  hint?: string;
  badge?: ReactNode;
}) {
  return (
    <div className="mb-3 flex items-center justify-between">
      <div className="flex items-center gap-2">
        <h2 className="text-[12.5px] font-medium text-[#c7d3e0]">{title}</h2>
        {badge}
      </div>
      {hint ? <span className="text-[10.5px] text-[#5d6b80]">{hint}</span> : null}
    </div>
  );
}

const badgeTone: Record<string, string> = {
  muted: "bg-slate-500/10 text-[#7d8da1]",
  sky: "bg-sky-400/10 text-sky-300",
  amber: "bg-amber-400/10 text-amber-300",
  rose: "bg-rose-400/10 text-rose-300",
  emerald: "bg-emerald-400/10 text-emerald-300",
};

export function Badge({
  children,
  tone = "muted",
}: {
  children: ReactNode;
  tone?: keyof typeof badgeTone;
}) {
  return (
    <span
      className={`rounded px-1.5 py-[1px] text-[9.5px] font-medium ${badgeTone[tone] ?? badgeTone.muted}`}
    >
      {children}
    </span>
  );
}

export type DotState = "ok" | "warn" | "off" | "idle";

const dotColor: Record<DotState, string> = {
  ok: "bg-emerald-400",
  warn: "bg-amber-400",
  off: "bg-rose-400",
  idle: "bg-slate-600",
};

export function StatusDot({ state }: { state: DotState }) {
  return (
    <span className="relative grid h-2.5 w-2.5 shrink-0 place-items-center">
      {state === "ok" ? (
        <span className="absolute h-2.5 w-2.5 animate-ping rounded-full bg-emerald-400/30" />
      ) : null}
      <span className={`h-1.5 w-1.5 rounded-full ${dotColor[state]}`} />
    </span>
  );
}

/** 只读展示行，用于尚未接入的区域 */
export function Field({
  label,
  value,
  suffix,
  hint,
  mono = false,
}: {
  label: string;
  value: string;
  suffix?: string;
  hint?: string;
  mono?: boolean;
}) {
  return (
    <label className="block">
      <span className="mb-1.5 block text-[11px] text-[#7d8da1]">{label}</span>
      <div className="flex items-center gap-2 rounded-lg border border-[#1e2836] bg-[#0b1119] px-3 py-2">
        <input
          readOnly
          value={value}
          className={`pointer-events-none min-w-0 flex-1 bg-transparent text-[12.5px] text-[#7d8da1] outline-none ${
            mono ? "font-mono" : ""
          }`}
        />
        {suffix ? <span className="shrink-0 text-[10.5px] text-[#5d6b80]">{suffix}</span> : null}
      </div>
      {hint ? <span className="mt-1 block text-[10px] text-[#4f5d70]">{hint}</span> : null}
    </label>
  );
}

export function Input({
  label,
  value,
  onChange,
  placeholder,
  type = "text",
  suffix,
  hint,
  mono = false,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
  type?: "text" | "password" | "number";
  suffix?: string;
  hint?: string;
  mono?: boolean;
}) {
  return (
    <label className="block">
      <span className="mb-1.5 block text-[11px] text-[#7d8da1]">{label}</span>
      <div className="flex items-center gap-2 rounded-lg border border-[#1e2836] bg-[#0b1119] px-3 py-2 transition-colors focus-within:border-sky-500/60">
        <input
          type={type}
          value={value}
          placeholder={placeholder}
          onChange={(event) => onChange(event.target.value)}
          className={`min-w-0 flex-1 bg-transparent text-[12.5px] text-[#e6edf3] outline-none placeholder:text-[#42505f] ${
            mono ? "font-mono" : ""
          }`}
        />
        {suffix ? <span className="shrink-0 text-[10.5px] text-[#5d6b80]">{suffix}</span> : null}
      </div>
      {hint ? <span className="mt-1 block text-[10px] text-[#4f5d70]">{hint}</span> : null}
    </label>
  );
}

export function Select<T extends string>({
  label,
  value,
  onChange,
  options,
}: {
  label: string;
  value: T;
  onChange: (value: T) => void;
  options: { value: T; label: string }[];
}) {
  return (
    <label className="block">
      <span className="mb-1.5 block text-[11px] text-[#7d8da1]">{label}</span>
      <select
        value={value}
        onChange={(event) => onChange(event.target.value as T)}
        className="w-full appearance-none rounded-lg border border-[#1e2836] bg-[#0b1119] px-3 py-2 text-[12.5px] text-[#e6edf3] outline-none transition-colors focus:border-sky-500/60"
      >
        {options.map((option) => (
          <option key={option.value} value={option.value} className="bg-[#0b1119]">
            {option.label}
          </option>
        ))}
      </select>
    </label>
  );
}

const buttonVariant = {
  primary: "bg-sky-500 text-[#04121b] hover:bg-sky-400 disabled:bg-sky-500/40",
  ghost:
    "border border-[#1e2836] text-[#c7d3e0] hover:bg-[#16202c] disabled:text-[#4f5d70] disabled:hover:bg-transparent",
  subtle: "bg-[#16202c] text-[#c7d3e0] hover:bg-[#1c2735] disabled:text-[#4f5d70]",
};

export function Button({
  children,
  onClick,
  variant = "ghost",
  disabled = false,
}: {
  children: ReactNode;
  onClick?: () => void;
  variant?: keyof typeof buttonVariant;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      disabled={disabled}
      onClick={onClick}
      className={`inline-flex items-center gap-1.5 rounded-lg px-3.5 py-1.5 text-[11.5px] font-medium transition-colors disabled:cursor-not-allowed ${buttonVariant[variant]}`}
    >
      {children}
    </button>
  );
}
