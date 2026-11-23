.class public final Lx0;
.super Ljava/lang/Object;
.source "r8-map-id-c5c0cd684d31c58582637553854fee8d2dc6b37f0cd3ff992e105af1656452fd"

# interfaces
.implements Lb1;


# instance fields
.field public final synthetic a:B

.field public final synthetic b:I


# direct methods
.method public synthetic constructor <init>(IB)V
    .registers 3

    .line 1
    iput-byte p2, p0, Lx0;->a:B

    .line 2
    .line 3
    iput p1, p0, Lx0;->b:I

    .line 4
    .line 5
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 6
    .line 7
    .line 8
    return-void
.end method


# virtual methods
.method public final apply()I
    .registers 2

    .line 1
    iget-byte v0, p0, Lx0;->a:B

    .line 2
    .line 3
    packed-switch v0, :pswitch_data_0

    .line 4
    .line 5
    .line 6
    const/4 v0, 0x5

    .line 7
    iget p0, p0, Lx0;->b:I

    .line 8
    .line 9
    add-int/2addr v0, p0

    .line 10
    return v0

    .line 11
    :pswitch_0
    const/4 v0, 0x6

    .line 12
    iget p0, p0, Lx0;->b:I

    .line 13
    .line 14
    mul-int/2addr v0, p0

    .line 15
    return v0

    .line 16
    nop

    .line 17
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
