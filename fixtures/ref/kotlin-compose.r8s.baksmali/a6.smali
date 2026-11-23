.class public final synthetic La6;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"

# interfaces
.implements Lu1;


# instance fields
.field public final synthetic a:B

.field public final synthetic b:Lb6;


# direct methods
.method public synthetic constructor <init>(Lb6;IB)V
    .registers 4

    .line 1
    iput-byte p3, p0, La6;->a:B

    .line 2
    .line 3
    iput-object p1, p0, La6;->b:Lb6;

    .line 4
    .line 5
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 6
    .line 7
    .line 8
    return-void
.end method


# virtual methods
.method public final f(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    .line 1
    iget-byte v0, p0, La6;->a:B

    .line 2
    .line 3
    iget-object p0, p0, La6;->b:Lb6;

    .line 4
    .line 5
    check-cast p1, Lu0;

    .line 6
    .line 7
    check-cast p2, Ljava/lang/Integer;

    .line 8
    .line 9
    packed-switch v0, :pswitch_data_0

    .line 10
    .line 11
    .line 12
    const/16 p2, 0x37

    .line 13
    .line 14
    invoke-static {p2}, Lk7;->j(I)I

    .line 15
    .line 16
    .line 17
    move-result p2

    .line 18
    invoke-virtual {p0, p1, p2}, Lb6;->c(Lu0;I)V

    .line 19
    .line 20
    .line 21
    sget-object p0, Ld1;->k:Ld1;

    .line 22
    .line 23
    return-object p0

    .line 24
    :pswitch_0
    const/4 p2, 0x7

    .line 25
    invoke-static {p2}, Lk7;->j(I)I

    .line 26
    .line 27
    .line 28
    move-result p2

    .line 29
    invoke-virtual {p0, p1, p2}, Lb6;->b(Lu0;I)V

    .line 30
    .line 31
    .line 32
    sget-object p0, Ld1;->k:Ld1;

    .line 33
    .line 34
    return-object p0

    .line 35
    :pswitch_1
    const/4 p2, 0x1

    .line 36
    invoke-static {p2}, Lk7;->j(I)I

    .line 37
    .line 38
    .line 39
    move-result p2

    .line 40
    invoke-virtual {p0, p1, p2}, Lb6;->a(Lu0;I)V

    .line 41
    .line 42
    .line 43
    sget-object p0, Ld1;->k:Ld1;

    .line 44
    .line 45
    return-object p0

    .line 46
    nop

    .line 47
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
