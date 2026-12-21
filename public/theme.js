try {
  const scheme = localStorage.getItem('scheme');
  const meta = document.querySelector('meta[name="color-scheme"]');
  // Default to dark; 'system' explicitly follows OS preference.
  if (meta && (scheme === 'dark' || scheme === 'light' || scheme === 'system')) meta.content = scheme === 'system' ? 'light dark' : scheme;
} catch { /* Keep the built-in dark default when storage is disabled. */ }
