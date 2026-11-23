.class public final Lw0;
.super Ljava/lang/Object;
.source "r8-map-id-c5c0cd684d31c58582637553854fee8d2dc6b37f0cd3ff992e105af1656452fd"

# interfaces
.implements Lb1;


# static fields
.field public static final b:Lw0;

.field public static final c:Lw0;


# instance fields
.field public final synthetic a:B


# direct methods
.method static synthetic constructor <clinit>()V
    .registers 2

    .line 1
    new-instance v0, Lw0;

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    invoke-direct {v0, v1}, Lw0;-><init>(B)V

    .line 5
    .line 6
    .line 7
    sput-object v0, Lw0;->b:Lw0;

    .line 8
    .line 9
    new-instance v0, Lw0;

    .line 10
    .line 11
    const/4 v1, 0x1

    .line 12
    invoke-direct {v0, v1}, Lw0;-><init>(B)V

    .line 13
    .line 14
    .line 15
    sput-object v0, Lw0;->c:Lw0;

    .line 16
    .line 17
    return-void
.end method

.method public synthetic constructor <init>(B)V
    .registers 2

    .line 1
    iput-byte p1, p0, Lw0;->a:B

    .line 2
    .line 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 4
    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final apply()I
    .registers 1

    .line 1
    iget-byte p0, p0, Lw0;->a:B

    .line 2
    .line 3
    packed-switch p0, :pswitch_data_0

    .line 4
    .line 5
    .line 6
    const/4 p0, -0x1

    .line 7
    return p0

    .line 8
    :pswitch_0
    const/4 p0, 0x5

    .line 9
    return p0

    .line 10
    nop

    .line 11
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
