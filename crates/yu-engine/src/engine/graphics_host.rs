use super::*;

impl yu_rt::event::GraphicsHost for TraceHost {
    fn apply_event(&mut self, ev: &yu_rt::event::VmEvent) {
        if let yu_rt::event::VmEvent::DomainCall {
            domain,
            name,
            args,
            frame,
            script,
            pc,
        } = ev
        {
            self.log_domain(*domain, name, args, *frame, *script, *pc);
            self.rows_name =
                (*domain == yu_rt::event::Domain::Graphics).then_some((name.clone(), *frame));
        }
        if let yu_rt::event::VmEvent::FrameStart { frame } = ev {
            self.frame = *frame;
        }
        self.inner.apply_event(ev);
        if let Some((name, frame)) = self.rows_name.take() {
            self.log_rows(&name, frame, false);
        }
        if let yu_rt::event::VmEvent::FrameEnd { frame, .. } = ev {
            self.sink.queue_snapshot(*frame);
        }
    }

    fn pointer(&self) -> Option<(i64, i64)> {
        self.inner.pointer()
    }

    fn apply_numbered_cg(&mut self, batch: yu_rt::event::NumberedCg<'_>) {
        if self.sink.open() {
            let mut id = batch.prefix.to_vec();
            for (i, name) in batch.names.iter().enumerate() {
                id.truncate(batch.prefix.len());
                id.extend_from_slice(name);
                id.extend_from_slice(batch.suffix);
                let args = [
                    yu_rt::event::ArgValue::new(0, yu_rt::value::Value::Str(id.clone())),
                    yu_rt::event::ArgValue::new(batch.slot, yu_rt::value::Value::Int(i as i64 + 1)),
                ];
                self.log_domain(
                    yu_rt::event::Domain::Graphics,
                    "CG",
                    &args,
                    batch.frame,
                    Some(batch.script),
                    Some(batch.pc),
                );
            }
        }
        let frame = batch.frame;
        self.inner.apply_numbered_cg(batch);
        self.log_rows("CG", frame, true);
    }

    fn apply_cg(
        &mut self,
        id: &[u8],
        idno: Option<i64>,
        args: &[yu_rt::event::ArgValue],
        frame: u64,
        script: Option<u32>,
        pc: Option<u32>,
    ) {
        let mut all = Vec::with_capacity(args.len() + 2);
        all.push(yu_rt::event::ArgValue::new(
            0,
            yu_rt::value::Value::Str(id.to_vec()),
        ));
        if let Some(n) = idno {
            all.push(yu_rt::event::ArgValue::new(1, yu_rt::value::Value::Int(n)));
        }
        all.extend_from_slice(args);
        self.log_domain(
            yu_rt::event::Domain::Graphics,
            "CG",
            &all,
            frame,
            script,
            pc,
        );
        self.inner.apply_cg(id, idno, args, frame, script, pc);
        self.log_rows("CG", frame, false);
    }

    fn apply_domain(
        &mut self,
        domain: yu_rt::event::Domain,
        name: &str,
        args: &[yu_rt::event::ArgValue],
        frame: u64,
        script: Option<u32>,
        pc: Option<u32>,
    ) {
        self.log_domain(domain, name, args, frame, script, pc);
        self.inner
            .apply_domain(domain, name, args, frame, script, pc);
        if domain == yu_rt::event::Domain::Graphics {
            self.log_rows(name, frame, false);
        }
    }

    fn query(
        &mut self,
        command: &str,
        args: &[yu_rt::event::ArgValue],
    ) -> Result<yu_rt::value::Value, yu_diag::Diag> {
        let pointer = self.inner.pointer();
        let result = self.inner.query(command, args);
        if self.sink.open() {
            let value = match &result {
                Ok(v) => format!("\"result\":{}", yu_rt::json::value_json(v)),
                Err(d) => format!("\"error\":\"{}\"", d.code.replace('"', "'")),
            };
            let pointer = match pointer {
                Some((x, y)) => format!(",\"pointer\":[{x},{y}]"),
                None => String::new(),
            };
            self.sink.write(&format!(
                "{{\"frame\":{},\"kind\":\"query_result\",\"name\":\"{command}\",\"args\":{}{pointer},{value}}}",
                self.frame,
                yu_rt::json::args_json(args)
            ));
        }
        result
    }

    fn note_asset_size(&mut self, key: &[u8], width: u32, height: u32) {
        self.inner.note_asset_size(key, width, height);
    }

    fn note_movie(&mut self, key: &[u8], info: yu_rt::event::MovieInfo) {
        self.inner.note_movie(key, info);
    }

    fn set_pointer(&mut self, x: i64, y: i64) {
        self.inner.set_pointer(x, y);
    }

    fn capture_layer(
        &mut self,
        id: &[u8],
    ) -> Result<Option<yu_rt::event::CapturedImage>, yu_diag::Diag> {
        self.inner.capture_layer(id)
    }

    fn restore_layer(
        &mut self,
        id: &[u8],
        image: &yu_rt::event::CapturedImage,
    ) -> Result<bool, yu_diag::Diag> {
        self.inner.restore_layer(id, image)
    }
}
