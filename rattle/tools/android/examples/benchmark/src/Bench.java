// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

import java.io.DataInputStream;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;

/** The tests of main.rt, as an ordinary app would have them. Android's runtime compiles this while it runs. */
public final class Bench {
    static final int FLAGS = 32768, NUMBERS = 4096, SIDE = 32, CELLS = SIDE * SIDE;
    static volatile int seed = 1;

    static final byte[] bytes = new byte[FLAGS];
    static final int[] numbers = new int[NUMBERS];
    static final int[] table = new int[256];
    static final double[] a = new double[CELLS], b = new double[CELLS], c = new double[CELLS];

    interface Test {
        long run(int seed);
    }

    static int fibonacci(int n) {
        return n < 2 ? n : fibonacci(n - 1) + fibonacci(n - 2);
    }

    static long calls(int seed) {
        return fibonacci(21 + seed);
    }

    static long primes(int seed) {
        byte[] flags = bytes;
        for (int i = 0; i < FLAGS; i++) flags[i] = 1;
        int count = 0;
        for (int i = 1 + seed; i < FLAGS; i++) {
            if (flags[i] == 1) {
                count++;
                for (int multiple = i + i; multiple < FLAGS; multiple += i) flags[multiple] = 0;
            }
        }
        return count;
    }

    static int random(int x) {
        x ^= x << 13;
        x ^= x >>> 17;
        return x ^ (x << 5);
    }

    static long sort(int seed) {
        int[] numbers = Bench.numbers;
        int state = seed;
        for (int i = 0; i < NUMBERS; i++) {
            state = random(state);
            numbers[i] = state >>> 1;
        }
        for (int gap = NUMBERS / 2; gap > 0; gap /= 2) {
            for (int i = gap; i < NUMBERS; i++) {
                int number = numbers[i];
                int at = i;
                while (at >= gap && numbers[at - gap] > number) {
                    numbers[at] = numbers[at - gap];
                    at -= gap;
                }
                numbers[at] = number;
            }
        }
        int digest = 0;
        for (int i = 0; i < NUMBERS; i++) digest = digest * 31 + numbers[i];
        return digest & 0xffffffffL;
    }

    static long matrix(int seed) {
        double[] a = Bench.a, b = Bench.b, c = Bench.c;
        double step = seed == 1 ? 0.5 : 0.25;
        double value = 1;
        for (int i = 0; i < CELLS; i++) {
            a[i] = value;
            b[i] = value - 100;
            value += step;
        }
        double trace = 0;
        for (int row = 0; row < SIDE; row++) {
            for (int column = 0; column < SIDE; column++) {
                double sum = 0;
                for (int i = 0; i < SIDE; i++) sum += a[row * SIDE + i] * b[i * SIDE + column];
                c[row * SIDE + column] = sum;
            }
            trace += c[row * SIDE + row];
        }
        return Double.doubleToRawLongBits(trace);
    }

    static long fractal(int seed) {
        double step = seed == 1 ? 0.0625 : 0.125;
        long total = 0;
        double y = -1;
        for (int row = 0; row < 32; row++) {
            double x = -1.5;
            for (int column = 0; column < 32; column++) {
                double a = 0, b = 0;
                int i = 0;
                while (i < 200 && a * a + b * b < 4) {
                    double next = a * a - b * b + x;
                    b = (a + a) * b + y;
                    a = next;
                    i++;
                }
                total += i;
                x += step;
            }
            y += step;
        }
        return total;
    }

    static long checksum(int seed) {
        byte[] bytes = Bench.bytes;
        int[] table = Bench.table;
        for (int i = 0; i < 256; i++) {
            int entry = i;
            for (int bit = 0; bit < 8; bit++) entry = (entry & 1) == 1 ? (entry >>> 1) ^ 0xedb88320 : entry >>> 1;
            table[i] = entry;
        }
        int state = seed;
        for (int i = 0; i < FLAGS; i++) {
            state = state * 1103515245 + 12345;
            bytes[i] = (byte) (state >>> 16);
        }
        int crc = -1;
        for (int i = 0; i < FLAGS; i++) crc = (crc >>> 8) ^ table[(crc ^ bytes[i]) & 255];
        return ~crc & 0xffffffffL;
    }

    static long repeat(Test test, int passes) {
        long result = 0;
        for (int pass = 0; pass < passes; pass++) result = test.run(seed);
        return result;
    }

    public static void main(String[] arguments) throws IOException {
        Test[] tests = {Bench::calls, Bench::primes, Bench::sort, Bench::matrix, Bench::fractal, Bench::checksum};
        DataInputStream input = new DataInputStream(System.in);
        for (int test = input.read(); test >= 0; test = input.read()) {
            int passes = Integer.reverseBytes(input.readInt());
            byte[] answer = ByteBuffer.allocate(8).order(ByteOrder.LITTLE_ENDIAN).putLong(repeat(tests[test], passes)).array();
            System.out.write(answer, 0, 8);
            System.out.flush();
        }
    }
}
