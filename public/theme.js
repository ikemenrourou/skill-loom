try {
  const scheme = localStorage.getItem('scheme');
  if (scheme === 'dark' || scheme === 'light') document.querySelector('meta[name="color-scheme"]').content = scheme;
} catch { /* Use system preference when local storage is disabled. */ }
