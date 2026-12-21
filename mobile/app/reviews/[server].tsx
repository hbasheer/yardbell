import { useLocalSearchParams } from 'expo-router'
import { RouteServer, routeParam } from '@/places/RouteServer'
import { ReviewsScreen } from '@/reviews/ReviewsScreen'

export default function ReviewsRoute() {
  const params = useLocalSearchParams<{ server: string; r?: string }>()
  return (
    <RouteServer id={routeParam(params.server)}>
      {(server, count) => <ReviewsScreen server={server} multipleServers={count > 1} asked={routeParam(params.r)} />}
    </RouteServer>
  )
}
