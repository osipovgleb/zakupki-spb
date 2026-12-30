// The same Markdown renderer as Kanzo task descriptions. It escapes raw HTML
// before formatting. Codex also wraps destinations containing spaces in <...>.
function chatMarkdown(source){
  // Kanzo joins paragraph lines with <br> before detecting bare URLs.
  // Mark them up first so a link cannot swallow the next line or punctuation.
  return source.replace(/^```[^\n]*\n[\s\S]*?(?:^```[^\n]*|(?![\s\S]))|`[^`\n]*`|\]\(<((?:https?:\/\/|file:\/\/\/)[^<>\n]+)>\)|\[[^\]\n]*\]\(https?:\/\/[^\s)]+\)|(?<![^\s(])(https?:\/\/[^\s<>()\[\]]+)/gim,
    (match,url,bare)=>{
      if(url)return ']('+url.replace(/[ ()]/g,c=>'%'+c.charCodeAt(0).toString(16))+')';
      if(!bare)return match;
      const href=bare.replace(/[.,;:!?»]+$/u,'');
      return '['+href+']('+href+')'+bare.slice(href.length);
    });
}

function chatMessageBody(m,reveal){
  if(m.role!=='assistant')return el('div',{},m.text);
  return richText(m.text,'chat-answer',reveal);
}

function journalNote(text){
  const node=richText(text,'journal-note');
  for(const link of node.querySelectorAll('a')){
    if(link.textContent===link.getAttribute('href'))link.textContent=link.host+' ↗';
  }
  return node;
}

function richText(text,style,reveal){
  const node=el('div',{class:'md '+style});
  node.innerHTML=markdown(chatMarkdown(text));
  for(const link of node.querySelectorAll('a')){
    if(link.protocol==='https:'||link.protocol==='http:'){
      link.rel='noopener noreferrer';
      link.title=link.href;
    }else if(reveal&&link.protocol==='file:'){
      // Never pass generated file URLs to Kanzo's generic /open handler.
      const file=el('button',{type:'button',class:'chat-file',title:'Показать файл в Finder',
        onclick:()=>reveal(link.href)},icon('folder'),...link.childNodes);
      link.replaceWith(file);
    }else link.replaceWith(...link.childNodes);
  }
  return node;
}
