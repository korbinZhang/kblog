(function () {
  var form = document.querySelector('form[data-editor-form]');
  if (!form) return;
  var markdownInput = form.querySelector('input[name="markdown"]');
  var contentInput = form.querySelector('input[name="content"]');
  var root = document.documentElement;

  var isDark = function () {
    var theme = root.getAttribute('data-theme');
    if (theme === 'dark') return true;
    if (theme === 'light') return false;
    return window.matchMedia('(prefers-color-scheme: dark)').matches;
  };

  var dark = isDark();
  var options = {
    cdn: '/vditor',
    mode: 'ir',
    lang: 'zh_CN',
    icon: 'ant',
    theme: dark ? 'dark' : 'classic',
    value: markdownInput.value,
    cache: { enable: false },
    preview: {
      theme: { current: dark ? 'dark' : 'light' },
      hljs: { style: dark ? 'monokai' : 'github' }
    }
  };
  var uploadUrl = form.getAttribute('data-upload-url');
  if (uploadUrl) {
    options.upload = {
      url: uploadUrl,
      fieldName: 'file',
      multiple: true,
      max: 20 * 1024 * 1024,
      accept: 'image/*,.pdf,.zip,.gz,.mp3,.mp4,.webm,.wav,.ogg,.txt,.md'
    };
  }
  var vditor = new Vditor('editor', options);

  var applyTheme = function (isDarkMode) {
    vditor.setTheme(
      isDarkMode ? 'dark' : 'light',
      isDarkMode ? 'dark' : 'light',
      isDarkMode ? 'monokai' : 'github'
    );
  };

  document.addEventListener('kblog-theme-change', function (event) {
    applyTheme(event.detail ? event.detail.dark : isDark());
  });

  form.addEventListener('submit', function () {
    markdownInput.value = vditor.getValue();
    contentInput.value = vditor.getHTML();
  });
})();
