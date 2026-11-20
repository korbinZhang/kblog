(function () {
  var form = document.querySelector('form[data-upload-form]');
  var copyButtons = document.querySelectorAll('[data-copy-url]');

  if (form) {
    var status = document.querySelector('[data-upload-status]');
    var input = form.querySelector('input[type="file"]');
    var button = form.querySelector('button[type="submit"]');

    var showError = function (text) {
      status.textContent = text;
      status.hidden = false;
    };

    var resetButton = function () {
      button.disabled = false;
      button.textContent = '上传';
    };

    form.addEventListener('submit', function (event) {
      event.preventDefault();
      if (!input.files || input.files.length === 0) {
        showError('请先选择文件');
        return;
      }
      var data = new FormData();
      for (var i = 0; i < input.files.length; i++) {
        data.append('file', input.files[i]);
      }
      status.hidden = true;
      button.disabled = true;
      button.textContent = '上传中…';
      fetch(form.getAttribute('data-upload-url'), { method: 'POST', body: data })
        .then(function (response) { return response.json(); })
        .then(function (result) {
          var payload = result.data || {};
          var errFiles = payload.errFiles || [];
          var succCount = payload.succMap ? Object.keys(payload.succMap).length : 0;
          if (result.code !== 0 || errFiles.length > 0) {
            var lines = result.msg ? [result.msg] : [];
            lines = lines.concat(errFiles);
            if (succCount > 0) {
              lines.push('已成功上传 ' + succCount + ' 个文件，刷新页面可查看');
            }
            showError(lines.join('；'));
            resetButton();
            return;
          }
          var year = new URLSearchParams(window.location.search).get('year');
          var suffix = year ? '&year=' + encodeURIComponent(year) : '';
          window.location.href = form.getAttribute('data-upload-url') + '?uploaded=1' + suffix;
        })
        .catch(function () {
          showError('上传失败，请重试');
          resetButton();
        });
    });
  }

  copyButtons.forEach(function (button) {
    button.addEventListener('click', function () {
      var url = window.location.origin + button.getAttribute('data-copy-url');
      var done = function () {
        var old = button.textContent;
        button.textContent = '已复制';
        window.setTimeout(function () { button.textContent = old; }, 1500);
      };
      if (navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(url).then(done, function () {
          window.prompt('复制链接', url);
        });
      } else {
        window.prompt('复制链接', url);
      }
    });
  });
})();
