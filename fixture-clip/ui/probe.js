(async () => {
  const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
  const until = async (check, label) => {
    for (let i = 0; i < 80; i++) {
      if (check()) return;
      await wait(20);
    }
    throw new Error(label);
  };
  const require = (value, label) => { if (!value) throw new Error(label); };
  try {
    if (query.value || view !== "all") {
      clearTimeout(searchTimer);
      query.value = "";
      send({action:"search",query:""});
      send({action:"filter",view:"all"});
      await wait(100);
    }
    await until(() => entries.children.length >= 6 && view === "all", "history did not render");
    const count = entries.children.length;
    const title = getComputedStyle(entries.querySelector(".row-title"));
    const titleWeight = title.fontWeight;
    const filterFont = getComputedStyle(filter);
    require(parseFloat(title.fontSize) === 13 && Number(title.fontWeight) === 400,
      "unexpected Clip row type");
    require(parseFloat(filterFont.fontSize) === 13 && Number(filterFont.fontWeight) === 400,
      "unexpected Clip filter type");
    if (count > 20) {
      require(!rail.hidden, "scrollbar missing");
      const sizeBefore = thumb.style.height;
      viewport.dispatchEvent(new WheelEvent("wheel", {bubbles:true,cancelable:true,deltaY:230}));
      const samples = [];
      const times = [];
      let priorFrame = performance.now();
      const deadline = priorFrame + 1500;
      while (performance.now() < deadline) {
        const stamp = await new Promise(resolve => requestAnimationFrame(resolve));
        if (samples.length) times.push(stamp-priorFrame);
        priorFrame = stamp;
        samples.push(viewport.scrollTop);
        if (viewport.scrollTop >= 229) break;
      }
      require(samples.every((value,i) => !i || samples[i-1] <= value), "wheel moved backwards");
      if (noMotion.matches) require(samples[0] >= 225, "reduced motion was ignored");
      else require(new Set(samples).size >= 5 && samples.at(-1) >= 225, "wheel did not animate to the target");
      require(thumb.style.height === sizeBefore, "the thumb changed size while scrolling");
      times.sort((a,b)=>a-b);
      send({action:"probe",result:{ok:true,count,positions:new Set(samples).size,thumb:sizeBefore,p95:times[Math.ceil(times.length*.95)-1],max:times.at(-1)}});
    } else {
      if (settingsMenu.hidden) options.click();
      const pause = settingsMenu.querySelector('[data-setting="pause"]');
      require(!settingsMenu.hidden && getComputedStyle(settingsMenu).borderRadius === "8px", "settings popover did not render");
      settingsMenu.querySelector("button").dispatchEvent(new KeyboardEvent("keydown",{key:"ArrowDown",bubbles:true}));
      require(document.activeElement.dataset.setting === "startup", "settings keyboard navigation failed");
      pause.click();
      await until(() => pause.getAttribute("aria-checked")==="true", "pause did not take effect");
      pause.click();
      await until(() => pause.getAttribute("aria-checked")==="false", "recording did not resume");
      settingsMenu.querySelector('[data-setting="clear"]').click();
      require(clearDialog.open && document.activeElement.value === "cancel", "clear confirmation did not focus cancel");
      clearDialog.querySelector('[value="cancel"]').click();
      await until(() => !clearDialog.open, "cancel did not dismiss clear confirmation");
      require(entries.children.length === count, "cancel cleared history");
      options.click();
      options.dispatchEvent(new KeyboardEvent("keydown",{key:"Escape",bubbles:true,cancelable:true}));
      require(settingsMenu.hidden && document.activeElement === options, "Escape did not return focus to settings");
      query.focus();
      require(getComputedStyle(query).outlineStyle === "none" &&
        getComputedStyle(query.closest(".search")).outlineWidth === "2px",
        "search should have one focus ring around the entire control");
      query.value = "ПРОВЕРИТЬ";
      query.dispatchEvent(new Event("input",{bubbles:true}));
      await until(() => entries.children.length === 1, "search did not find the matching text");
      query.value = "";
      query.dispatchEvent(new Event("input",{bubbles:true}));
      await until(() => entries.children.length === count, "clearing search did not restore the rows");
      filter.click();
      Array.from(types.children).find(button => button.textContent==="Картинки").click();
      await until(() => entries.children.length===1 && $("filterLabel").textContent==="Картинки", "image filter failed");
      filter.click();
      Array.from(types.children).find(button => button.textContent==="Все записи").click();
      await until(() => entries.children.length===count, "all filter failed");
      send({action:"probe",result:{ok:true,count,font:titleWeight,filter:filterFont.fontWeight,settings:true}});
      entries.querySelector(".pick").click();
    }
  } catch (error) {
    send({action:"probe",result:{ok:false,error:String(error)}});
  }
})();
