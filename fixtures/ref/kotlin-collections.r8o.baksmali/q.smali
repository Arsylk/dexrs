.class public final Lq;
.super Ljava/lang/Object;
.source "r8-map-id-10151859955b8e2b978276bdf59e0d2629aeda561c94ff16f8ebf0e8acba6381"

# interfaces
.implements Lj0;


# instance fields
.field public final synthetic a:B

.field public final b:Ljava/lang/Object;


# direct methods
.method public constructor <init>(Lb0;)V
    .registers 3

    .line 1
    const/4 v0, 0x0

    .line 2
    iput-byte v0, p0, Lq;->a:B

    .line 3
    .line 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 5
    .line 6
    .line 7
    iput-object p1, p0, Lq;->b:Ljava/lang/Object;

    .line 8
    .line 9
    return-void
.end method

.method public constructor <init>(Lh;Lh;)V
    .registers 3

    const/4 p1, 0x1

    iput-byte p1, p0, Lq;->a:B

    .line 10
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p2, p0, Lq;->b:Ljava/lang/Object;

    return-void
.end method


# virtual methods
.method public final iterator()Ljava/util/Iterator;
    .registers 2

    .line 1
    iget-byte v0, p0, Lq;->a:B

    .line 2
    .line 3
    packed-switch v0, :pswitch_data_0

    .line 4
    .line 5
    .line 6
    new-instance v0, Lz;

    .line 7
    .line 8
    invoke-direct {v0, p0}, Lz;-><init>(Lq;)V

    .line 9
    .line 10
    .line 11
    return-object v0

    .line 12
    :pswitch_0
    iget-object p0, p0, Lq;->b:Ljava/lang/Object;

    .line 13
    .line 14
    check-cast p0, Lb0;

    .line 15
    .line 16
    invoke-virtual {p0}, Lb0;->iterator()Ljava/util/Iterator;

    .line 17
    .line 18
    .line 19
    move-result-object p0

    .line 20
    return-object p0

    .line 21
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
