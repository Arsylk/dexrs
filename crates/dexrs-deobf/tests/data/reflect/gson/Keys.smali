# A key table and a scalar a gson-style adapter could reach (DEOBF 4.1 rule (a), 4.4 rule (b)).
.class public final Lg/Keys;
.super Ljava/lang/Object;

.field static final KEY:[I
.field static N:I

.method static constructor <clinit>()V
    .registers 2
    const/4 v0, 0x3
    new-array v0, v0, [I
    fill-array-data v0, :d
    sput-object v0, Lg/Keys;->KEY:[I
    const/4 v1, 0x7
    sput v1, Lg/Keys;->N:I
    return-void
    :d
    .array-data 4
        0x1
        0x2
        0x3
    .end array-data
.end method

.method public static dec(I)I
    .registers 2
    sget-object v0, Lg/Keys;->KEY:[I
    aget v0, v0, p0
    return v0
.end method
