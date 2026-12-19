/** Climate fields the car reported. A missing field means that control is hidden. */

export interface ClimateLive {
  fan?: number
  auto?: boolean
  front_defrost?: boolean
  rear_defrost?: boolean
  max_defrost?: boolean
  wheel?: boolean
  seats?: Partial<Record<SeatId, number>>
  cool?: Partial<Record<"fl" | "fr", number>>
  auto_seat?: Partial<Record<"fl" | "fr", boolean>>
  keeper?: string
  overheat?: string
}

export type SeatId = "fl" | "fr" | "rl" | "rc" | "rr"

export const SEAT_LABEL: Record<SeatId, string> = {
  fl: "Driver",
  fr: "Passenger",
  rl: "Rear left",
  rc: "Rear center",
  rr: "Rear right",
}
