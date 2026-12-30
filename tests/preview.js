// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

// In-process presentation and layout checks. Only available in a preview build.
(async()=>{
  const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms));
  const report={frames:[],issues:[],width:innerWidth,height:innerHeight,scale:devicePixelRatio};
  function check(condition,description){if(!condition)throw Error(description)}
  async function frame(name){
    $('toast').hidden=true;
    await wait(340);
    const root=dialog.open?dialog:document.body;
    for(const node of root.querySelectorAll('button,h1,h2,.expert-row,select,.hb-node,.hb-toolbar')){
      if(!node.getClientRects().length || node.closest('[hidden]'))continue;
      const r=node.getBoundingClientRect();
      if(r.right>innerWidth+1 || r.left< -1 || (!node.matches('.hb-node')&&node.scrollWidth>node.clientWidth+3)){
        if(report.issues.length<16)report.issues.push(name+' '+node.className+' '+node.textContent.trim().slice(0,20));
      }
    }
    await new Promise((resolve,reject)=>{
      const timer=setTimeout(()=>reject(Error('Frame timeout')),8000);
      window.frameDone=()=>{clearTimeout(timer);resolve()};
      window.ipc.postMessage('frame:'+name);
    });
    report.frames.push(name);
  }
  try{
    lang='en';theme='dark';setTheme();go('home');
    if(window.previewMode==='walkthrough'){
      // Timed captures come from the same renderer and commands as normal use.
      const show=async(name)=>{await frame(name)};
      await show('01-home');
      await act('demo');await show('02-demo');
      go('experts');await show('03-experts');
      await act('train-2');await show('04-data');
      await act('next');await act('profile-balanced');await show('05-profile');
      await act('start');check(project.experts[1].epochs===24,'Independent training');
      await show('06-trained');
      go('builder');window.canvasTest.action('auto');await show('07-graph');
      window.canvasTest.chooseNode(5);window.canvasTest.revealProperties();await show('08-mean');
      window.canvasTest.action('run');check(page==='playground','Playground');
      text='';playground();await show('09-playground');
      for(const [i,s] of ['Please','Please send','Please send my','Please send my invoice'].entries()){
        text=s;$('query').value=s;await show('10-type-'+i);
      }
      compare='1';playground();await show('11-compare');
      await act('run');check(output.result.active===33161,'Classification');
      await show('12-result');
      go('builder');await show('13-active');
      await save();await show('14-saved');
      report.ok=true;window.ipc.postMessage('report:'+JSON.stringify(report));return;
    }
    await frame('home');
    await act('demo');
    check(project.experts.length===3,'demo');
    await frame('builder');
    check(!view.querySelector('.hb-run').disabled,'Graph validation');
    window.canvasTest.chooseNode(5);window.canvasTest.revealProperties();await frame('properties');
    window.canvasTest.chooseEdge('1-2-0');window.canvasTest.action('delete');
    check(project.graph.edges.length===6,'Delete link');
    window.canvasTest.action('undo');check(project.graph.edges.length===7,'Undo');
    window.canvasTest.action('redo');check(project.graph.edges.length===6,'Redo');
    window.canvasTest.action('auto');check(project.graph.edges.length===7,'Auto Connect');
    window.canvasTest.action('arrange');
    await act('go-experts');await frame('experts');
    await act('go-playground');
    compare='1';playground();await act('run');
    check(output?.result.trace.length===6 && output.baseline.active<output.result.active,'Prediction and comparison');
    await frame('playground');
    go('builder');await frame('active');
    await save();check(!dirty,'Save');
    await act('go-settings');await frame('settings');
    await act('about');
    check(dialog.open && dialog.textContent.includes('me@olegfed.ru'),'Copyright contact');
    check(dialog.querySelector('.terms')?.textContent==='GPLv3 + Commercial License','License options');
    check($('licenseText').textContent.includes('END OF TERMS AND CONDITIONS'),'Full GPL');
    check($('thirdPartyText').textContent.includes('webview2-com'),'Dependencies');
    await frame('about');closeModal();
    lang='ru';theme='light';setTheme();go('builder');await frame('builder-ru');
    go('experts');await frame('experts-ru');
    await act('add');$('expertName').value='Поддержка';await frame('wizard-ru');
    await act('next');await act('next');await act('profile-custom');await frame('custom-ru');closeModal();
    go('playground');await frame('playground-ru');
    go('settings');await frame('settings-ru');
    await act('about');check(dialog.querySelector('.terms')?.textContent==='GPLv3 + коммерческая лицензия','Russian license options');await frame('about-ru');closeModal();
    go('home');await frame('home-ru');
    lang='en';theme='dark';setTheme();go('home');
    await act('create');$('projectName').value='Scratch';await act('new');
    check(project.experts.length===0,'New project');
    for(const [name,kind] of [['Words','word'],['Letters','char']]){
      await act('add');$('expertName').value=name;await act('kind-'+kind);await act('next');await act('next');
      await act('start');
      check(project.experts.at(-1)?.name===name,'Train '+name);
    }
    go('builder');window.canvasTest.action('auto');check(project.graph.nodes.length===5,'Connect scratch project');
    const prediction=await rpc('predict',{text:'Please send a receipt',graph:project.graph});check(prediction.result.active===16646,'Run scratch graph');
    go('experts');await act('duplicate-1');check(project.experts.length===3,'Duplicate');
    await act('export-2');await act('import');check(project.experts.length===4,'Import');
    await mutate('remove',{id:4});check(project.experts.length===3,'Remove');
    dirty=false;await act('open');check(project.name==='Help desk'&&project.graph.nodes.length===6,'Reload');
    await act('test-1');text='Where is my delivery?';playground();await act('run');
    check(output.result.trace.length===3,'Single expert test');
    report.ok=true;
  }catch(e){report.error=e.message;report.at=String(e.stack).slice(0,500)}
  window.ipc.postMessage('report:'+JSON.stringify(report));
})();
