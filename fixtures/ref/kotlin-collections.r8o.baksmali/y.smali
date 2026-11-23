.class public final Ly;
.super Ljava/lang/Object;
.source "r8-map-id-10151859955b8e2b978276bdf59e0d2629aeda561c94ff16f8ebf0e8acba6381"

# interfaces
.implements Lj0;


# instance fields
.field public final synthetic a:B

.field public final b:Lj0;

.field public final c:Lh;


# direct methods
.method public synthetic constructor <init>(Lj0;Lh;B)V
    .registers 4

    .line 1
    iput-byte p3, p0, Ly;->a:B

    .line 2
    .line 3
    iput-object p1, p0, Ly;->b:Lj0;

    .line 4
    .line 5
    iput-object p2, p0, Ly;->c:Lh;

    .line 6
    .line 7
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 8
    .line 9
    .line 10
    return-void
.end method


# virtual methods
.method public final iterator()Ljava/util/Iterator;
    .registers 2

    .line 1
    iget-byte v0, p0, Ly;->a:B

    .line 2
    .line 3
    packed-switch v0, :pswitch_data_0

    .line 4
    .line 5
    .line 6
    new-instance v0, Ln0;

    .line 7
    .line 8
    invoke-direct {v0, p0}, Ln0;-><init>(Ly;)V

    .line 9
    .line 10
    .line 11
    return-object v0

    .line 12
    :pswitch_0
    new-instance v0, Lx;

    .line 13
    .line 14
    invoke-direct {v0, p0}, Lx;-><init>(Ly;)V

    .line 15
    .line 16
    .line 17
    return-object v0

    .line 18
    nop

    .line 19
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
