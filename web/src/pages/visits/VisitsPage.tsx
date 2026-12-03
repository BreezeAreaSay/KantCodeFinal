// Экран «Выезды»: куда инспектор едет в выбранный день, в каком порядке и как это выглядит на карте.
// Порядок объезда и длину маршрута считает сервер; здесь только список, карта и ссылка в Яндекс Карты.
import { useMemo, useState } from "react";
import { Link } from "react-router-dom";
import { useMeta, useVisits } from "../../api/hooks";
import type { Meta, VisitPoint } from "../../api/types";
import { fmtDayMonth, fmtNumber, plural } from "../../lib/format";
import { useInspector } from "../../state/inspector";
import { Badge, Button, Card, DemoTag, Empty, ErrorBox, Input, Loading, Segmented } from "../../ui";
import { RouteMap } from "./RouteMap";
import { CITY_CENTER, yandexRouteUrl, type LatLon, type Scene, type Stop } from "./route";
import "./visits.css";

type Scope = "mine" | "all";

const SCOPES: { value: Scope; label: string }[] = [
  { value: "mine", label: "Мои" },
  { value: "all", label: "Все" },
];

/** Точка старта из настроек сервера (здание министерства) или null, если она не задана. */
function startFromSettings(start: Meta["map"]["start"]): LatLon | null {
  return start.lat != null && start.lon != null ? { lat: start.lat, lon: start.lon } : null;
}

/** «около 19 км по прямой»: сервер считает круг от старта и обратно, без учёта дорог. */
function lengthText(km: number): string {
  const rounded = Math.round(km);
  return rounded < 1 ? "меньше километра по прямой" : `около ${fmtNumber(rounded)} км по прямой`;
}

function VisitRow({ point, n }: { point: VisitPoint; n: number }) {
  const located = point.lat != null && point.lon != null;
  return (
    <li className="visits__row">
      <span className={`visits__num${located ? "" : " visits__num--off"}`}>{n}</span>
      <div className="visits__body">
        <div className="visits__line">
          <Link className="visits__address" to={`/houses/${point.house_id}`}>{point.address ?? "Адрес не указан"}</Link>
          {located ? null : <Badge tone="warning" title="Координаты дома не найдены, на карте его нет">нет координат</Badge>}
        </div>
        <div className="visits__line">
          <Badge>{point.kind}</Badge>
          {point.title ? <span>{point.title}</span> : null}
        </div>
        {point.prescription_id || point.demo || point.appeal_id != null ? (
          <div className="visits__line visits__refs">
            {point.prescription_id ? <span>предписание {point.prescription_id}</span> : null}
            {point.demo ? <DemoTag /> : null}
            {point.appeal_id != null ? <Link to={`/plan/${point.appeal_id}`}>обращение № {point.appeal_id}</Link> : null}
          </div>
        ) : null}
      </div>
    </li>
  );
}

function Visits({ today, map }: { today: string; map: Meta["map"] }) {
  const { inspectorId } = useInspector();
  const [day, setDay] = useState(today);
  const [scope, setScope] = useState<Scope>("mine");

  const ownStart = startFromSettings(map.start);
  const startLat = ownStart?.lat ?? CITY_CENTER.lat;
  const startLon = ownStart?.lon ?? CITY_CENTER.lon;

  const visits = useVisits({ day, inspector: scope === "mine" ? inspectorId : undefined, start_lat: startLat, start_lon: startLon });
  const data = visits.data;

  // Пока данных нет (загрузка, ошибка, пустой день), карта показывает город и точку старта.
  const scene = useMemo<Scene>(() => {
    const stops: Stop[] = [];
    (data?.points ?? []).forEach((p, i) => {
      if (p.lat != null && p.lon != null) stops.push({ n: i + 1, lat: p.lat, lon: p.lon, label: `${i + 1}. ${p.address ?? "Адрес не указан"}` });
    });
    return { start: { lat: startLat, lon: startLon }, stops, line: data?.ordered ?? false };
  }, [data, startLat, startLon]);

  const count = data?.points.length ?? 0;
  const dayText = day === today ? `сегодня, ${fmtDayMonth(day)}` : fmtDayMonth(day);
  // Ссылка есть только у маршрута, порядок которого посчитал сервер: иначе это был бы объезд по алфавиту.
  const routeUrl = data?.ordered && scene.stops.length > 0 ? yandexRouteUrl(scene.start, scene.stops) : null;

  return (
    <div className="page visits">
      <div className="spread">
        <h1>Выезды</h1>
        <div className="row">
          {day !== today ? <Button variant="ghost" onClick={() => setDay(today)}>Показать сегодня</Button> : null}
          <label className="row">
            <span className="secondary">Дата</span>
            <Input className="visits__date" type="date" value={day} onChange={(e) => setDay(e.target.value || today)} />
          </label>
          <Segmented label="Чьи выезды" value={scope} onChange={setScope} options={SCOPES} />
        </div>
      </div>

      <div className="visits__layout">
        <div className="visits__side">
          {visits.isPending ? <Loading /> : null}
          {visits.isError ? <ErrorBox error={visits.error} /> : null}

          {data && count === 0 ? (
            <Empty>{scope === "mine" ? "У вас" : "В отделе"} нет выездов на {dayText}.</Empty>
          ) : null}

          {data && count > 0 ? (
            <>
              <p className="visits__summary">
                <strong>{fmtNumber(count)} {plural(count, "выезд", "выезда", "выездов")}</strong> на {dayText}
                {data.km_straight != null ? (
                  <>, маршрут <span className="nowrap" title="Круг от точки старта через все адреса и обратно. По дорогам выйдет длиннее">{lengthText(data.km_straight)}</span></>
                ) : null}
              </p>
              {!data.ordered && data.note ? <p className="visits__note">{data.note}</p> : null}
              <Card flat>
                <ol className="visits__list">
                  {data.points.map((p, i) => <VisitRow key={`${p.kind}-${p.prescription_id ?? p.appeal_id ?? i}`} point={p} n={i + 1} />)}
                </ol>
              </Card>
            </>
          ) : null}
        </div>

        <div className="visits__mapbox">
          <RouteMap scene={scene} yandexKey={map.yandex_key} />
          <div className="visits__under">
            {routeUrl ? (
              <a className="btn visits__open" href={routeUrl} target="_blank" rel="noopener noreferrer" title="Откроется в новой вкладке">
                Открыть маршрут в Яндекс Картах
              </a>
            ) : null}
            <div className="visits__notes">
              {scene.line && scene.stops.length > 0 ? <p>Линия соединяет адреса по прямой в порядке объезда, дорог она не учитывает.</p> : null}
              {ownStart ? null : <p>Точка старта не задана: маршрут считается от центра города. Адрес министерства задаётся в настройках.</p>}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

export function VisitsPage() {
  const meta = useMeta();
  // «Сегодня» и настройки карты приходят с сервера: без них непонятно, какой день и откуда считать маршрут.
  if (!meta.data) {
    return (
      <div className="page">
        <h1>Выезды</h1>
        {meta.isError ? <ErrorBox error={meta.error} /> : <Loading />}
      </div>
    );
  }
  return <Visits today={meta.data.today} map={meta.data.map} />;
}
