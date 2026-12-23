pub struct GlossaryHit {
    pub pos: &'static str,
    pub meaning_vi: &'static str,
    pub nuance_vi: &'static str,
}

fn candidate_lemmas(word: &str) -> Vec<String> {
    let w = word.trim().to_lowercase();
    let mut out = vec![w.clone()];
    if w.ends_with("ies") && w.len() > 4 {
        out.push(format!("{}y", &w[..w.len() - 3]));
    }
    if w.ends_with("es") && w.len() > 4 {
        out.push(w[..w.len() - 2].to_string());
        out.push(w[..w.len() - 1].to_string());
    }
    if w.ends_with('s') && !w.ends_with("ss") && w.len() > 3 {
        out.push(w[..w.len() - 1].to_string());
    }
    if w.ends_with("ed") && w.len() > 4 {
        out.push(w[..w.len() - 2].to_string());
        out.push(w[..w.len() - 1].to_string());
        if w.ends_with("ied") {
            out.push(format!("{}y", &w[..w.len() - 3]));
        }
    }
    if w.ends_with("ing") && w.len() > 5 {
        out.push(w[..w.len() - 3].to_string());
        out.push(format!("{}e", &w[..w.len() - 3]));
    }
    out
}

pub fn lookup(word: &str, domain: &str) -> Option<GlossaryHit> {
    if domain != "it" {
        return None;
    }
    for lemma in candidate_lemmas(word) {
        if let Some(hit) = lookup_it(&lemma) {
            return Some(hit);
        }
    }
    None
}

fn lookup_it(w: &str) -> Option<GlossaryHit> {
    match w {
        "state" => Some(GlossaryHit { pos: "noun", meaning_vi: "trạng thái (dữ liệu / ứng dụng)", nuance_vi: "Trạng thái dữ liệu hiện tại của ứng dụng/component trong React, Redux, Backend." }),
        "props" => Some(GlossaryHit { pos: "noun", meaning_vi: "thuộc tính truyền vào (Properties)", nuance_vi: "Tham số truyền từ component cha xuống component con." }),
        "property" => Some(GlossaryHit { pos: "noun", meaning_vi: "thuộc tính (Object / Class / CSS)", nuance_vi: "Trường dữ liệu gắn với đối tượng hoặc thuộc tính CSS." }),
        "thread" => Some(GlossaryHit { pos: "noun", meaning_vi: "luồng thực thi (CPU / Multi-threading)", nuance_vi: "Đơn vị thực thi lệnh nhỏ nhất trong một tiến trình." }),
        "process" => Some(GlossaryHit { pos: "noun / verb", meaning_vi: "tiến trình hệ điều hành / xử lý dữ liệu", nuance_vi: "Chương trình đang chạy trong bộ nhớ có không gian địa chỉ riêng." }),
        "string" => Some(GlossaryHit { pos: "noun", meaning_vi: "chuỗi ký tự (String)", nuance_vi: "Kiểu dữ liệu dạng văn bản trong lập trình." }),
        "argument" => Some(GlossaryHit { pos: "noun", meaning_vi: "đối số truyền vào hàm", nuance_vi: "Giá trị thực tế truyền vào khi gọi hàm hoặc lệnh CLI." }),
        "parameter" => Some(GlossaryHit { pos: "noun", meaning_vi: "tham số khai báo của hàm", nuance_vi: "Biến khai báo trong định nghĩa hàm để nhận đối số." }),
        "return" => Some(GlossaryHit { pos: "verb", meaning_vi: "trả về kết quả (từ hàm)", nuance_vi: "Kết thúc hàm và trả giá trị về nơi gọi." }),
        "resolve" => Some(GlossaryHit { pos: "verb", meaning_vi: "hoàn thành Promise / phân giải (DNS, xung đột Git)", nuance_vi: "Xử lý thành công tác vụ bất đồng bộ hoặc giải quyết xung đột." }),
        "reject" => Some(GlossaryHit { pos: "verb", meaning_vi: "từ chối / báo lỗi Promise", nuance_vi: "Trả về trạng thái thất bại của Promise." }),
        "promise" => Some(GlossaryHit { pos: "noun", meaning_vi: "đối tượng bất đồng bộ (Promise)", nuance_vi: "Đại diện cho kết quả tương lai của một tác vụ bất đồng bộ." }),
        "callback" => Some(GlossaryHit { pos: "noun", meaning_vi: "hàm gọi lại (Callback)", nuance_vi: "Hàm truyền vào hàm khác để thực thi sau khi hoàn tất." }),
        "closure" => Some(GlossaryHit { pos: "noun", meaning_vi: "bao đóng (Closure)", nuance_vi: "Hàm ghi nhớ phạm vi biến bên ngoài ngay cả khi hàm cha đã xong." }),
        "scope" => Some(GlossaryHit { pos: "noun", meaning_vi: "phạm vi truy cập biến (Scope)", nuance_vi: "Vùng code mà biến/hàm có thể truy cập được." }),
        "context" => Some(GlossaryHit { pos: "noun", meaning_vi: "ngữ cảnh thực thi (Execution / React Context)", nuance_vi: "Môi trường chứa trạng thái hoặc chia sẻ dữ liệu toàn cục." }),
        "hook" => Some(GlossaryHit { pos: "noun", meaning_vi: "hàm móc (React Hook / Webhook / OS Hook)", nuance_vi: "Cơ chế gắn logic vào vòng đời hoặc sự kiện hệ thống." }),
        "mount" => Some(GlossaryHit { pos: "verb", meaning_vi: "gắn vào DOM / gắn ổ đĩa (Mount)", nuance_vi: "Khởi tạo và chèn component vào DOM lần đầu tiên." }),
        "render" => Some(GlossaryHit { pos: "verb", meaning_vi: "kết xuất / hiển thị giao diện", nuance_vi: "Chuyển dữ liệu/code thành giao diện trên màn hình." }),
        "payload" => Some(GlossaryHit { pos: "noun", meaning_vi: "dữ liệu truyền tải (API Body / gói tin)", nuance_vi: "Phần dữ liệu chính trong HTTP request, gói tin hoặc action." }),
        "endpoint" => Some(GlossaryHit { pos: "noun", meaning_vi: "điểm cuối API (API Endpoint)", nuance_vi: "URL cụ thể trên server tiếp nhận yêu cầu API." }),
        "middleware" => Some(GlossaryHit { pos: "noun", meaning_vi: "phần mềm / hàm trung gian", nuance_vi: "Lớp xử lý nằm giữa request và response." }),
        "instance" => Some(GlossaryHit { pos: "noun", meaning_vi: "thể hiện của lớp / máy ảo đang chạy", nuance_vi: "Đối tượng khởi tạo từ Class hoặc máy chủ ảo trên Cloud." }),
        "interface" => Some(GlossaryHit { pos: "noun", meaning_vi: "giao diện kiểu dữ liệu / giao diện người dùng", nuance_vi: "Khuôn mẫu cấu trúc thuộc tính/phương thức hoặc UI." }),
        "immutable" => Some(GlossaryHit { pos: "adj", meaning_vi: "bất biến (không sửa trực tiếp sau khi tạo)", nuance_vi: "Mọi cập nhật đều tạo bản sao mới thay vì sửa trực tiếp." }),
        "concurrency" => Some(GlossaryHit { pos: "noun", meaning_vi: "xử lý đồng thời (Concurrency)", nuance_vi: "Xử lý nhiều tác vụ đan xen trong cùng khoảng thời gian." }),
        "deadlock" => Some(GlossaryHit { pos: "noun", meaning_vi: "khóa chết (Deadlock)", nuance_vi: "Hai hay nhiều luồng chờ tài nguyên của nhau gây treo cứng." }),
        "latency" => Some(GlossaryHit { pos: "noun", meaning_vi: "độ trễ (mạng / hệ thống)", nuance_vi: "Thời gian từ lúc gửi yêu cầu đến lúc nhận phản hồi." }),
        "throughput" => Some(GlossaryHit { pos: "noun", meaning_vi: "thông lượng / băng thông xử lý", nuance_vi: "Số lượng request hoặc dữ liệu xử lý được trên đơn vị thời gian." }),
        "resilient" => Some(GlossaryHit { pos: "adj", meaning_vi: "chịu lỗi & tự phục hồi tốt", nuance_vi: "Hệ thống vẫn hoạt động ổn định khi có sự cố cục bộ." }),
        "deprecated" => Some(GlossaryHit { pos: "adj", meaning_vi: "đã lỗi thời / sắp ngừng hỗ trợ", nuance_vi: "API/tính năng vẫn chạy nhưng không khuyến khích dùng nữa." }),
        "refactor" => Some(GlossaryHit { pos: "verb", meaning_vi: "tái cấu trúc mã nguồn", nuance_vi: "Làm sạch, tối ưu code mà không đổi hành vi bên ngoài." }),
        "deploy" => Some(GlossaryHit { pos: "verb", meaning_vi: "triển khai lên môi trường chạy thực tế", nuance_vi: "Đưa bản build lên Production/Staging." }),
        "runtime" => Some(GlossaryHit { pos: "noun", meaning_vi: "môi trường thực thi / thời gian chạy", nuance_vi: "Giai đoạn chương trình chạy hoặc môi trường như Node.js/JVM." }),
        "cache" => Some(GlossaryHit { pos: "noun / verb", meaning_vi: "bộ nhớ đệm (Cache)", nuance_vi: "Lưu tạm kết quả để truy xuất nhanh lần sau." }),
        "debounce" => Some(GlossaryHit { pos: "verb / noun", meaning_vi: "chống dội / trì hoãn thực thi", nuance_vi: "Chỉ chạy hàm sau khi người dùng ngừng thao tác một khoảng thời gian." }),
        "throttle" => Some(GlossaryHit { pos: "verb / noun", meaning_vi: "giới hạn tần suất gọi", nuance_vi: "Đảm bảo hàm chỉ chạy tối đa 1 lần trong mỗi khoảng thời gian." }),
        "commit" => Some(GlossaryHit { pos: "verb / noun", meaning_vi: "lưu bản ghi thay đổi (Git Commit)", nuance_vi: "Ghi nhận một tập thay đổi vào lịch sử Git hoặc giao dịch DB." }),
        "merge" => Some(GlossaryHit { pos: "verb", meaning_vi: "gộp nhánh (Git Merge) / hợp nhất", nuance_vi: "Kết hợp thay đổi từ nhánh khác vào nhánh hiện tại." }),
        "rebase" => Some(GlossaryHit { pos: "verb", meaning_vi: "chuyển gốc nhánh (Git Rebase)", nuance_vi: "Áp lại các commit lên đầu một nhánh mới cho lịch sử thẳng." }),
        "dependency" => Some(GlossaryHit { pos: "noun", meaning_vi: "thư viện phụ thuộc (Dependency)", nuance_vi: "Gói/module bên ngoài mà dự án cần để chạy." }),
        "pipeline" => Some(GlossaryHit { pos: "noun", meaning_vi: "chuỗi quy trình tự động (CI/CD / Data Pipeline)", nuance_vi: "Chuỗi bước xử lý nối tiếp nhau tự động." }),
        "schema" => Some(GlossaryHit { pos: "noun", meaning_vi: "lược đồ cấu trúc dữ liệu", nuance_vi: "Định nghĩa cấu trúc bảng DB hoặc định dạng JSON." }),
        "token" => Some(GlossaryHit { pos: "noun", meaning_vi: "mã xác thực (Auth Token) / đơn vị từ (LLM Token)", nuance_vi: "Chuỗi xác thực phiên đăng nhập hoặc đơn vị xử lý của AI." }),
        "socket" => Some(GlossaryHit { pos: "noun", meaning_vi: "cổng kết nối mạng (Socket / WebSocket)", nuance_vi: "Đầu cuối giao tiếp hai chiều qua mạng." }),
        "buffer" => Some(GlossaryHit { pos: "noun", meaning_vi: "vùng nhớ đệm (Buffer)", nuance_vi: "Vùng bộ nhớ tạm chứa dữ liệu nhị phân đang đọc/ghi." }),
        "overflow" => Some(GlossaryHit { pos: "noun", meaning_vi: "tràn bộ nhớ / tràn khung (Overflow)", nuance_vi: "Dữ liệu vượt quá kích thước vùng nhớ hoặc khung hiển thị." }),
        _ => None,
    }
}
