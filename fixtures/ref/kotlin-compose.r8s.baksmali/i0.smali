.class public final synthetic Li0;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"

# interfaces
.implements Lu1;


# instance fields
.field public final synthetic a:B

.field public final synthetic b:Ljava/lang/Object;

.field public final synthetic c:I


# direct methods
.method public synthetic constructor <init>(Ljava/lang/Object;IB)V
    .registers 4

    .line 1
    iput-byte p3, p0, Li0;->a:B

    .line 2
    .line 3
    iput-object p1, p0, Li0;->b:Ljava/lang/Object;

    .line 4
    .line 5
    iput p2, p0, Li0;->c:I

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
    iget-byte v0, p0, Li0;->a:B

    .line 2
    .line 3
    iget v1, p0, Li0;->c:I

    .line 4
    .line 5
    iget-object p0, p0, Li0;->b:Ljava/lang/Object;

    .line 6
    .line 7
    packed-switch v0, :pswitch_data_0

    .line 8
    .line 9
    .line 10
    check-cast p0, Ljava/lang/String;

    .line 11
    .line 12
    check-cast p1, Lu0;

    .line 13
    .line 14
    check-cast p2, Ljava/lang/Integer;

    .line 15
    .line 16
    or-int/lit8 v1, v1, 0x1

    .line 17
    .line 18
    invoke-static {v1}, Lk7;->j(I)I

    .line 19
    .line 20
    .line 21
    move-result p2

    .line 22
    invoke-static {p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->Text(Ljava/lang/String;Lu0;I)V

    .line 23
    .line 24
    .line 25
    sget-object p0, Ld1;->k:Ld1;

    .line 26
    .line 27
    return-object p0

    .line 28
    :pswitch_0
    check-cast p0, Ljava/util/List;

    .line 29
    .line 30
    check-cast p1, Lu0;

    .line 31
    .line 32
    check-cast p2, Ljava/lang/Integer;

    .line 33
    .line 34
    or-int/lit8 v1, v1, 0x1

    .line 35
    .line 36
    invoke-static {v1}, Lk7;->j(I)I

    .line 37
    .line 38
    .line 39
    move-result p2

    .line 40
    invoke-static {p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->Early(Ljava/util/List;Lu0;I)V

    .line 41
    .line 42
    .line 43
    sget-object p0, Ld1;->k:Ld1;

    .line 44
    .line 45
    return-object p0

    .line 46
    :pswitch_1
    check-cast p0, Ljava/util/List;

    .line 47
    .line 48
    check-cast p1, Lu0;

    .line 49
    .line 50
    check-cast p2, Ljava/lang/Integer;

    .line 51
    .line 52
    or-int/lit8 v1, v1, 0x1

    .line 53
    .line 54
    invoke-static {v1}, Lk7;->j(I)I

    .line 55
    .line 56
    .line 57
    move-result p2

    .line 58
    invoke-static {p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->KeyedList(Ljava/util/List;Lu0;I)V

    .line 59
    .line 60
    .line 61
    sget-object p0, Ld1;->k:Ld1;

    .line 62
    .line 63
    return-object p0

    .line 64
    :pswitch_2
    check-cast p0, Ljava/util/List;

    .line 65
    .line 66
    check-cast p1, Lu0;

    .line 67
    .line 68
    check-cast p2, Ljava/lang/Integer;

    .line 69
    .line 70
    or-int/lit8 v1, v1, 0x1

    .line 71
    .line 72
    invoke-static {v1}, Lk7;->j(I)I

    .line 73
    .line 74
    .line 75
    move-result p2

    .line 76
    invoke-static {p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->Early(Ljava/util/List;Lu0;I)V

    .line 77
    .line 78
    .line 79
    sget-object p0, Ld1;->k:Ld1;

    .line 80
    .line 81
    return-object p0

    .line 82
    nop

    .line 83
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
