.class public final synthetic Lj0;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"

# interfaces
.implements Lu1;


# instance fields
.field public final synthetic a:B

.field public final synthetic b:I

.field public final synthetic c:I


# direct methods
.method public synthetic constructor <init>(IIB)V
    .registers 4

    .line 1
    iput-byte p3, p0, Lj0;->a:B

    .line 2
    .line 3
    iput p1, p0, Lj0;->b:I

    .line 4
    .line 5
    iput p2, p0, Lj0;->c:I

    .line 6
    .line 7
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 8
    .line 9
    .line 10
    return-void
.end method


# virtual methods
.method public final f(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 5

    .line 1
    iget-byte v0, p0, Lj0;->a:B

    .line 2
    .line 3
    iget v1, p0, Lj0;->c:I

    .line 4
    .line 5
    iget p0, p0, Lj0;->b:I

    .line 6
    .line 7
    check-cast p1, Lu0;

    .line 8
    .line 9
    check-cast p2, Ljava/lang/Integer;

    .line 10
    .line 11
    or-int/lit8 v1, v1, 0x1

    .line 12
    .line 13
    packed-switch v0, :pswitch_data_0

    .line 14
    .line 15
    .line 16
    invoke-static {v1}, Lk7;->j(I)I

    .line 17
    .line 18
    .line 19
    move-result p2

    .line 20
    invoke-static {p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->Intrinsic(ILu0;I)V

    .line 21
    .line 22
    .line 23
    sget-object p0, Ld1;->k:Ld1;

    .line 24
    .line 25
    return-object p0

    .line 26
    :pswitch_0
    invoke-static {v1}, Lk7;->j(I)I

    .line 27
    .line 28
    .line 29
    move-result p2

    .line 30
    invoke-static {p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->Capturing(ILu0;I)V

    .line 31
    .line 32
    .line 33
    sget-object p0, Ld1;->k:Ld1;

    .line 34
    .line 35
    return-object p0

    .line 36
    :pswitch_1
    invoke-static {v1}, Lk7;->j(I)I

    .line 37
    .line 38
    .line 39
    move-result p2

    .line 40
    invoke-static {p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->Badge(ILu0;I)V

    .line 41
    .line 42
    .line 43
    sget-object p0, Ld1;->k:Ld1;

    .line 44
    .line 45
    return-object p0

    .line 46
    :pswitch_2
    invoke-static {v1}, Lk7;->j(I)I

    .line 47
    .line 48
    .line 49
    move-result p2

    .line 50
    invoke-static {p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->Mixed(ILu0;I)V

    .line 51
    .line 52
    .line 53
    sget-object p0, Ld1;->k:Ld1;

    .line 54
    .line 55
    return-object p0

    .line 56
    nop

    .line 57
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
