.class public final synthetic Lp0;
.super Ljava/lang/Object;
.source "r8-map-id-8c074b789b7d2bfb16a7197b0d1113ef9fd18f3f9cbf097ae645cffd76a73e8a"

# interfaces
.implements Lp;


# instance fields
.field public final synthetic a:B


# direct methods
.method public synthetic constructor <init>(B)V
    .registers 2

    .line 1
    iput-byte p1, p0, Lp0;->a:B

    .line 2
    .line 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 4
    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final a()Lo0;
    .registers 2

    .line 1
    iget-byte p0, p0, Lp0;->a:B

    .line 2
    .line 3
    packed-switch p0, :pswitch_data_0

    .line 4
    .line 5
    .line 6
    new-instance p0, Ljava/lang/RuntimeException;

    .line 7
    .line 8
    invoke-direct {p0}, Ljava/lang/RuntimeException;-><init>()V

    .line 9
    .line 10
    .line 11
    new-instance v0, Ln0;

    .line 12
    .line 13
    invoke-direct {v0, p0}, Ln0;-><init>(Ljava/lang/Throwable;)V

    .line 14
    .line 15
    .line 16
    new-instance p0, Lo0;

    .line 17
    .line 18
    invoke-direct {p0, v0}, Lo0;-><init>(Ljava/lang/Object;)V

    .line 19
    .line 20
    .line 21
    return-object p0

    .line 22
    :pswitch_0
    new-instance p0, Lo0;

    .line 23
    .line 24
    const-string v0, "kept"

    .line 25
    .line 26
    invoke-direct {p0, v0}, Lo0;-><init>(Ljava/lang/Object;)V

    .line 27
    .line 28
    .line 29
    return-object p0

    .line 30
    nop

    .line 31
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
